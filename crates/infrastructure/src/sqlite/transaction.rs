//! Transactions for use cases that write more than once.

use rustymem_application::{AppError, UnitOfWork};

use super::{SqliteStore, storage};

impl UnitOfWork for SqliteStore {
    // One transaction, or a savepoint inside the caller's.
    fn run(&self, operation: &mut dyn FnMut() -> Result<(), AppError>) -> Result<(), AppError> {
        self.atomically(operation)
    }
}

impl SqliteStore {
    /// Runs `operation` holding the write lock: a transaction of its own, or a savepoint inside
    /// the current one. On failure, a failed commit or release included, everything it wrote is
    /// rolled back and a failed rollback is reported with the first error, so the connection is
    /// never left with a transaction nobody will close.
    pub fn atomically<T>(
        &self,
        operation: impl FnOnce() -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let outermost = self.connection.is_autocommit();
        let (begin, commit, rollback) = if outermost {
            ("BEGIN IMMEDIATE", "COMMIT", "ROLLBACK")
        } else {
            (
                "SAVEPOINT step",
                "RELEASE step",
                "ROLLBACK TO step; RELEASE step",
            )
        };
        self.connection.execute_batch(begin).map_err(storage)?;
        let done = operation().and_then(|value| {
            self.connection
                .execute_batch(commit)
                .map(|()| value)
                .map_err(storage)
        });
        match done {
            Ok(value) => Ok(value),
            Err(error) if outermost && self.connection.is_autocommit() => Err(error),
            Err(error) => match self.connection.execute_batch(rollback) {
                Ok(()) => Err(error),
                Err(failed) => Err(AppError::Storage {
                    detail: format!("{error}; rollback failed: {failed}"),
                }),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_commit_leaves_no_transaction_open() {
        let store = SqliteStore::open_in_memory().unwrap();
        store
            .connection
            .execute_batch(
                "CREATE TABLE parent (id INTEGER PRIMARY KEY);
                 CREATE TABLE child (
                     parent INTEGER REFERENCES parent (id) DEFERRABLE INITIALLY DEFERRED
                 );",
            )
            .unwrap();
        // A deferred foreign key fails only at COMMIT, which leaves the transaction open.
        let broken = store.run(&mut || {
            store
                .connection
                .execute("INSERT INTO child (parent) VALUES (9)", [])
                .map(drop)
                .map_err(storage)
        });
        assert!(broken.is_err());
        assert!(store.connection.is_autocommit());
        store.run(&mut || Ok(())).unwrap();
    }

    #[test]
    fn a_nested_step_that_fails_undoes_only_itself() {
        let store = SqliteStore::open_in_memory().unwrap();
        store
            .connection
            .execute_batch("CREATE TABLE marks (word TEXT)")
            .unwrap();
        let mark = |word: &str| {
            store
                .connection
                .execute("INSERT INTO marks (word) VALUES (?1)", [word])
                .map(drop)
                .map_err(storage)
        };
        store
            .atomically(|| {
                mark("outer")?;
                let inner = store.atomically(|| {
                    mark("inner")?;
                    Err::<(), _>(AppError::Conflict)
                });
                assert!(matches!(inner, Err(AppError::Conflict)));
                Ok(())
            })
            .unwrap();
        let words: Vec<String> = store
            .connection
            .prepare("SELECT word FROM marks")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(words, ["outer"]);
        assert!(store.connection.is_autocommit());
    }
}
