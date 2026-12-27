//! A ready-made `Admin` model for Laravel for Rust.
//!
//! The `admins` table the jeffersongoncalves starter kits share, an admin login that lives beside
//! the app's user session guard ([`AdminSession`]), a provider for admin-only apps
//! ([`ActiveAdmins`]) and a cached admin count kept fresh on create and delete.

use std::hash::{DefaultHasher, Hash, Hasher};

use laravel::auth::{Authenticatable, RememberToken, RequestGuard, UserProvider};
use laravel::container::Registrar;
use laravel::db::Json;
use laravel::event::Event;
use laravel::foundation::ServiceProvider;
use laravel::hash::PasswordHash;
use laravel::http::Request;
use laravel::model::{Created, Deleted, create, model, update};
use laravel::time::{Timestamp, ToSpan};
use serde_json::Value;

/// Cache key of [`Admin::cached_count`]; forgotten whenever an admin is created or deleted.
pub const ADMINS_COUNT_CACHE_KEY: &str = "admins_count";

/// Session key that holds the logged-in admin, kept apart from the user guard's keys.
pub const SESSION_KEY: &str = "admin_auth";

#[model(table = "admins")]
#[derive(Authenticatable)]
pub struct Admin {
    pub id: i64,
    /// Inactive admins (`false`) can't log in and are logged out.
    #[default]
    pub status: bool,
    pub name: String,
    pub email: String,
    pub email_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    pub avatar_url: Option<String>,
    pub custom_fields: Option<Json<Value>>,
    pub locale: Option<String>,
    pub theme_color: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Admin {
    /// Create an active admin, hashing `password`.
    ///
    /// # Errors
    ///
    /// Fails when the email is taken or hashing fails.
    pub async fn register(name: &str, email: &str, password: &str) -> laravel::Result<Self> {
        create!(Admin {
            name: name.to_owned(),
            email: email.to_owned(),
            email_verified_at: None,
            password: laravel::hash::make(password).await?,
            remember_token: None,
            avatar_url: None,
            custom_fields: None,
            locale: None,
            theme_color: None,
        })
        .await
    }

    /// # Errors
    ///
    /// Fails when the query fails.
    pub async fn find_by_email(email: &str) -> laravel::Result<Option<Self>> {
        Self::query().filter(Self::email.eq(email)).first().await
    }

    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.status
    }

    #[must_use]
    pub const fn has_verified_email(&self) -> bool {
        self.email_verified_at.is_some()
    }

    /// # Errors
    ///
    /// Fails when the write fails.
    pub async fn mark_email_as_verified(&mut self) -> laravel::Result<()> {
        update!(self {
            email_verified_at: Some(Timestamp::now()),
        })
        .await?;
        Ok(())
    }

    /// # Errors
    ///
    /// Fails when the write fails.
    pub async fn activate(&mut self) -> laravel::Result<()> {
        update!(self { status: true }).await?;
        Ok(())
    }

    /// Keep the admin out; their sessions end on the next request.
    ///
    /// # Errors
    ///
    /// Fails when the write fails.
    pub async fn deactivate(&mut self) -> laravel::Result<()> {
        update!(self { status: false }).await?;
        Ok(())
    }

    /// Hash and store a new password; older admin sessions stop working.
    ///
    /// # Errors
    ///
    /// Fails when hashing or the write fails.
    pub async fn change_password(&mut self, password: &str) -> laravel::Result<()> {
        let hash = laravel::hash::make(password).await?;
        update!(self { password: hash }).await?;
        Ok(())
    }

    /// The number of admins, cached for a day under [`ADMINS_COUNT_CACHE_KEY`].
    ///
    /// # Errors
    ///
    /// Fails when the cache or the query fails.
    pub async fn cached_count() -> laravel::Result<u64> {
        laravel::cache::remember(ADMINS_COUNT_CACHE_KEY, 24.hours(), || async {
            Self::query().count().await
        })
        .await
    }

    /// Active admins.
    pub fn active() -> laravel::db::Builder<Self> {
        Self::query().filter(Self::status.eq(true))
    }
}

/// Changes whenever the password hash changes, so a password change ends older admin sessions.
// ponytail: SipHash of the stored bcrypt hash; it only detects a change, it proves nothing.
fn fingerprint(admin: &Admin) -> u64 {
    let mut hasher = DefaultHasher::new();
    admin.password.as_str().hash(&mut hasher);
    hasher.finish()
}

/// The admin login, beside the app's user session guard (an app has one session guard).
///
/// Protect admin routes with `.middleware(Authenticate::via::<AdminSession>())` and read the admin
/// with `Authenticated<Admin>`. Log in with [`AdminSession::attempt`] and out with
/// [`AdminSession::logout`]. Routes must be in the `web` group (they need the session).
#[derive(Debug, Clone, Copy, Default)]
pub struct AdminSession;

impl AdminSession {
    /// Log in the active admin with `email` and `password`. Regenerates the session id on success.
    ///
    /// # Errors
    ///
    /// Fails when the request has no session or a query fails. Wrong credentials are `Ok(None)`.
    pub async fn attempt(
        request: &Request,
        email: &str,
        password: &str,
    ) -> laravel::Result<Option<Admin>> {
        let Some(admin) = Admin::active()
            .filter(Admin::email.eq(email))
            .first()
            .await?
        else {
            // Hash anyway, so a missing account takes as long as a wrong password.
            let _ = laravel::hash::make(password).await;
            return Ok(None);
        };
        if !laravel::hash::check(password, &admin.password).await {
            return Ok(None);
        }
        Self::login(request, &admin)?;
        Ok(Some(admin))
    }

    /// Log `admin` in without a password check (after a 2FA step, an invite...).
    ///
    /// # Errors
    ///
    /// Fails when the request has no session.
    pub fn login(request: &Request, admin: &Admin) -> laravel::Result<()> {
        let session = request.session()?;
        session.regenerate()?;
        session.put(
            SESSION_KEY,
            serde_json::json!({ "id": admin.id, "fingerprint": fingerprint(admin).to_string() }),
        );
        Ok(())
    }

    /// # Errors
    ///
    /// Fails when the request has no session.
    pub fn logout(request: &Request) -> laravel::Result<()> {
        let session = request.session()?;
        session.forget(SESSION_KEY);
        session.regenerate()?;
        Ok(())
    }
}

impl RequestGuard for AdminSession {
    type User = Admin;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<Admin>> {
        let Ok(session) = request.session() else {
            return Ok(None);
        };
        let Some(stored) = session.get::<Value>(SESSION_KEY) else {
            return Ok(None);
        };
        let Some(id) = stored["id"].as_i64() else {
            return Ok(None);
        };
        Ok(Admin::active()
            .filter(Admin::id.eq(id))
            .first()
            .await?
            .filter(|admin| {
                stored["fingerprint"].as_str() == Some(&fingerprint(admin).to_string())
            }))
    }
}

/// Session guard provider for admin-only apps: `auth.session::<ActiveAdmins>()`. Finds only
/// active admins, so deactivating one logs them out.
#[derive(Debug, Clone, Copy, Default)]
pub struct ActiveAdmins;

impl UserProvider for ActiveAdmins {
    type User = Admin;

    async fn find(&self, id: &i64) -> laravel::Result<Option<Admin>> {
        Admin::active().filter(Admin::id.eq(*id)).first().await
    }

    async fn find_for_login(&self, login: &str) -> laravel::Result<Option<Admin>> {
        Admin::active().filter(Admin::email.eq(login)).first().await
    }

    async fn update_password(&self, admin: &Admin, password: &PasswordHash) -> laravel::Result<()> {
        let mut admin = admin.clone();
        update!(admin {
            password: password.clone(),
        })
        .await?;
        Ok(())
    }

    async fn update_remember_token(&self, admin: &Admin, token: &str) -> laravel::Result<()> {
        Admin::query()
            .filter(Admin::id.eq(admin.auth_id()))
            .update()
            .remember_token(Some(RememberToken(token.to_owned())))
            .await?;
        Ok(())
    }

    async fn mark_email_as_verified(&self, admin: &Admin) -> laravel::Result<()> {
        admin.clone().mark_email_as_verified().await
    }
}

async fn forget_count_on_create(_: Event<Created<Admin>>) -> laravel::Result<()> {
    laravel::cache::forget(ADMINS_COUNT_CACHE_KEY).await?;
    Ok(())
}

async fn forget_count_on_delete(_: Event<Deleted<Admin>>) -> laravel::Result<()> {
    laravel::cache::forget(ADMINS_COUNT_CACHE_KEY).await?;
    Ok(())
}

/// Registers the `admins` migration, the count-cache listeners, [`AdminSession`] and
/// [`ActiveAdmins`].
pub struct AdminServiceProvider;

impl ServiceProvider for AdminServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
        app.events().listen(forget_count_on_create);
        app.events().listen(forget_count_on_delete);
        app.instance(AdminSession);
        app.instance(ActiveAdmins);
    }
}

laravel::db::migrations!(fn migrations = "database/migrations");
