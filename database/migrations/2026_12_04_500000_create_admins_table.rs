use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("admins", |table| {
            table.id();
            table.boolean("status").default(true);
            table.string("name");
            table.string("email").unique();
            table.timestamp("email_verified_at").nullable();
            table.string("password");
            table.string("remember_token").length(100).nullable();
            table.string("avatar_url").nullable();
            table.json("custom_fields").nullable();
            table.string("locale").nullable();
            table.string("theme_color").nullable();
            table.timestamps();
        })
        .await?;
    Ok(())
}
