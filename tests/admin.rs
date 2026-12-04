use laravel::auth::{Authenticatable, Authenticate, Authenticated, UserProvider};
use laravel::config::Env;
use laravel::http::Request;
use laravel::testing::prelude::*;
use laravel_rust_admin::{
    ADMINS_COUNT_CACHE_KEY, ActiveAdmins, Admin, AdminServiceProvider, AdminSession,
};

fn param(request: &Request, name: &str) -> String {
    request
        .uri()
        .query()
        .unwrap_or_default()
        .split('&')
        .find_map(|pair| pair.strip_prefix(&format!("{name}=")))
        .unwrap_or_default()
        .to_owned()
}

fn app(db: &str) -> Application {
    Application::configure()
        .replace_env(Env::from_iter([
            ("APP_ENV", "testing"),
            (
                "APP_KEY",
                "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            ),
            ("SESSION_DRIVER", "memory"),
            ("CACHE_STORE", "memory"),
            ("DB_CONNECTION", "primary"),
            (
                "DATABASE_URL",
                &format!("sqlite://target/admin-{db}.sqlite?mode=rwc"),
            ),
        ]))
        .with_providers(|providers| {
            providers.add(AdminServiceProvider);
        })
        .with_routing(|route, _| {
            route.web(|route| {
                route.get(
                    "/admin/login",
                    async |request: Request| -> laravel::Result<String> {
                        let email = param(&request, "email");
                        let password = param(&request, "password");
                        Ok(
                            match AdminSession::attempt(&request, &email, &password).await? {
                                Some(admin) => format!("welcome {}", admin.name),
                                None => "denied".to_owned(),
                            },
                        )
                    },
                );
                route.get(
                    "/admin/logout",
                    async |request: Request| -> laravel::Result<String> {
                        AdminSession::logout(&request)?;
                        Ok("bye".to_owned())
                    },
                );
                route
                    .get("/admin", async |admin: Authenticated<Admin>| -> String {
                        format!("dashboard for {}", admin.name)
                    })
                    .middleware(Authenticate::via::<AdminSession>());
            });
        })
        .refresh_database()
        .create()
}

#[tokio::test]
async fn admins_log_in_beside_the_user_guard_and_get_locked_out() -> laravel::Result<()> {
    let app = app("session");
    app.scope(async || {
        let mut ada = Admin::register("Ada", "ada@acme.com", "secret-pass").await?;

        app.get("/admin").await.assert_status(401);
        app.get("/admin/login?email=ada@acme.com&password=wrong")
            .await
            .assert_see("denied");
        let login = app
            .get("/admin/login?email=ada@acme.com&password=secret-pass")
            .await;
        login.assert_see("welcome Ada");
        app.get("/admin")
            .with_cookies_from(&login)
            .await
            .assert_ok()
            .assert_see("dashboard for Ada");

        // A password change ends the session.
        ada.change_password("new-pass-123").await?;
        app.get("/admin")
            .with_cookies_from(&login)
            .await
            .assert_status(401);

        let again = app
            .get("/admin/login?email=ada@acme.com&password=new-pass-123")
            .await;
        app.get("/admin")
            .with_cookies_from(&again)
            .await
            .assert_ok();
        ada.deactivate().await?;
        app.get("/admin")
            .with_cookies_from(&again)
            .await
            .assert_status(401);
        app.get("/admin/login?email=ada@acme.com&password=new-pass-123")
            .await
            .assert_see("denied");

        ada.activate().await?;
        let third = app
            .get("/admin/login?email=ada@acme.com&password=new-pass-123")
            .await;
        let out = app.get("/admin/logout").with_cookies_from(&third).await;
        out.assert_see("bye");
        app.get("/admin")
            .with_cookies_from(&out)
            .await
            .assert_status(401);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn active_admins_provider_and_cached_count() -> laravel::Result<()> {
    app("provider")
        .scope(async || {
            let mut ada = Admin::register("Ada", "ada@acme.com", "secret-pass").await?;
            let admins = ActiveAdmins;
            assert!(admins.find_for_login("ada@acme.com").await?.is_some());
            admins.update_remember_token(&ada, "token-1").await?;
            assert_eq!(
                admins.find(&ada.id).await?.unwrap().remember_token(),
                Some("token-1")
            );
            ada.deactivate().await?;
            assert!(admins.find(&ada.id).await?.is_none());

            assert_eq!(Admin::cached_count().await?, 1);
            assert!(laravel::cache::has(ADMINS_COUNT_CACHE_KEY).await?);
            let bob = Admin::register("Bob", "bob@acme.com", "secret-pass").await?;
            assert_eq!(Admin::cached_count().await?, 2);
            bob.delete().await?;
            assert_eq!(Admin::cached_count().await?, 1);
            Ok(())
        })
        .await
}
