//! The move of 82 secrets out of the shared service of rustymem 0.8, cut and resumed.

use super::*;

// A database of schema 8 with 82 credentials whose secrets sit in the shared service.
fn schema_8_with_82_shared_secrets(path: &Path, keychain: &Keychain) {
    let old = create_at_schema(path, 8);
    old.execute(
        "INSERT INTO topics (name, created_at, updated_at) VALUES ('work', 1, 1)",
        [],
    )
    .unwrap();
    let shared = keychain.service(SHARED_SERVICE);
    for index in 0..82 {
        let name = format!("cred-{index:02}");
        old.execute(
            "INSERT INTO credentials (name, topic_id, kind, has_secret, created_at, updated_at)
             VALUES (?1, 1, 'other', 1, 1, 1)",
            [&name],
        )
        .unwrap();
        shared
            .put(&name, &SecretValue::new(&format!("s-{index}")).unwrap())
            .unwrap();
    }
}

#[test]
fn an_upgrade_from_schema_8_leaves_82_shared_secrets_alone_until_they_are_moved() {
    let (place, keychain, clock) = (Place::new(), Keychain::default(), Hands(Cell::new(100)));
    let path = place.file("old.db");
    schema_8_with_82_shared_secrets(&path, &keychain);
    let before = keychain.entries.borrow().clone();
    let store = SqliteStore::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), 10);
    let vault = vault(&store, &path, &keychain, &clock);
    assert_eq!(
        *keychain.entries.borrow(),
        before,
        "the upgrade touched no entry"
    );
    assert_eq!(vault.summary().unwrap().shared, 82);
    let first = CredentialName::new("cred-00").unwrap();
    assert_eq!(secret(&vault, &first).as_deref(), Some("s-0"));
    // The move stops after 40 new entries (a locked keychain); what moved stays moved, the
    // rest stays readable in the shared service, and a second run finishes it.
    keychain.writes_left.set(Some(40));
    let cut = MoveSharedSecrets::new(&store, &vault, &store).execute();
    assert!(
        matches!(cut, Err(AppError::HandoverIncomplete { moved: 40, ref left }) if left.len() == 42)
    );
    assert_eq!(vault.summary().unwrap().shared, 42);
    assert_eq!(keychain.accounts(SHARED_SERVICE).len(), 42);
    keychain.writes_left.set(None);
    let done = MoveSharedSecrets::new(&store, &vault, &store)
        .execute()
        .unwrap();
    assert_eq!(done.moved.len(), 42);
    assert_eq!(vault.summary().unwrap().shared, 0);
    assert_eq!(keychain.accounts(SHARED_SERVICE), Vec::<String>::new());
    let all = (0..82).all(|index| {
        let name = CredentialName::new(&format!("cred-{index:02}")).unwrap();
        secret(&vault, &name) == Some(format!("s-{index}"))
    });
    assert!(all, "every secret reads back from its own entry");
    assert_eq!(CredentialRepository::list(&store, None).unwrap().len(), 82);
}
