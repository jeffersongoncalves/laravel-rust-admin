![Laravel Rust Admin](banners/laravel-rust-admin.png)

# Laravel Rust Admin

[![Release](https://img.shields.io/github/v/release/jeffersongoncalves/laravel-rust-admin?style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-admin/releases)
[![Tests](https://img.shields.io/github/actions/workflow/status/jeffersongoncalves/laravel-rust-admin/tests.yml?branch=main&label=tests&style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-admin/actions/workflows/tests.yml)
[![License](https://img.shields.io/github/license/jeffersongoncalves/laravel-rust-admin?style=flat-square)](LICENSE.md)

A ready-made `Admin` model for [Laravel for Rust](https://laravel.com/rust). It's the admins table the jeffersongoncalves starter kits share, and it comes with:

- the `admins` migration (status, profile columns, custom fields)
- `AdminSession`, an admin login that works beside your app's user login
- `ActiveAdmins`, a session-guard provider for apps where only admins log in
- a cached admin count that resets when an admin is created or deleted

Rust port of [jeffersongoncalves/laravel-admin](https://github.com/jeffersongoncalves/laravel-admin).

> Laravel for Rust is in beta (0.x). This crate follows it and may break with it until 1.0.

## Installation

```toml
[dependencies]
laravel-rust-admin = { git = "https://github.com/jeffersongoncalves/laravel-rust-admin" }
```

```rust
use laravel_rust_admin::AdminServiceProvider;

.with_providers(|providers| {
    providers.add(AdminServiceProvider);
})
```

Run `migrate`. The crate creates the `admins` table.

## Admins beside users

A Laravel for Rust app has one session guard, which is usually your users (see [laravel-rust-user](https://github.com/jeffersongoncalves/laravel-rust-user)). `AdminSession` is a request guard that keeps the admin in its own session key (`admin_auth`), so both logins live side by side:

```rust
use laravel::auth::{Authenticate, Authenticated};
use laravel_rust_admin::{Admin, AdminSession};

route.web(|route| {
    route.post("/admin/login", async |request: Request, form: Form<Login>| -> laravel::Result<Redirect> {
        match AdminSession::attempt(&request, &form.email, &form.password).await? {
            Some(_) => Ok(Redirect::to("/admin")),
            None => Err(laravel::abort_with(422, "These credentials don't match.")),
        }
    });
    route.post("/admin/logout", async |request: Request| -> laravel::Result<Redirect> {
        AdminSession::logout(&request)?;
        Ok(Redirect::to("/admin/login"))
    });
    route
        .get("/admin", async |admin: Authenticated<Admin>| format!("Hello, {}", admin.name))
        .middleware(Authenticate::via::<AdminSession>());
});
```

How the admin session behaves:

- `attempt` only logs in active admins and regenerates the session id.
- A guest on a protected route gets `401`.
- Deactivating an admin ends their session on the next request. So does changing their password.
- `AdminSession::login(&request, &admin)` logs an admin in without a password check, for example after a 2FA step.

For an app where only admins log in, use the session guard instead: `.with_auth(|auth, _| { auth.session::<ActiveAdmins>(); })`.

## Usage

```rust
let mut ada = Admin::register("Ada", "ada@acme.com", "secret-pass").await?; // hashes the password
ada.mark_email_as_verified().await?;
ada.change_password("new-pass").await?;
ada.deactivate().await?;
ada.activate().await?;

let found = Admin::find_by_email("ada@acme.com").await?;
let total = Admin::cached_count().await?; // cached under "admins_count"
```

## Differences from the PHP package

- **A request guard instead of a second session guard.** Laravel for Rust has one session guard per app, so the PHP `admin` guard becomes `AdminSession`.
- **No inheritance or factory.** Use `laravel_rust_admin::Admin` as it is, and `Admin::register` in tests.
- **Inactive admins can't log in,** through either `AdminSession` or `ActiveAdmins`.
- **Count cache through events.** The observer that cleared `admins_count` is a listener on the model's `Created` and `Deleted` events.

## Testing

```bash
cargo test
```

## License

The MIT License (MIT). See [LICENSE](LICENSE.md).
