//! The records of versioned secrets (decision 0029): this database's namespace, the current
//! version of each credential's secret, and the journal of entries not settled yet.

use rusqlite::{OptionalExtension, params};
use rustymem_application::AppError;

use super::{SqliteStore, storage};

/// This database's keychain namespace and where it was claimed.
pub(crate) struct Installation {
    pub namespace: String,
    pub claimed_path: Option<String>,
}

/// The current version of a credential's secret and the build that wrote it, if another one.
pub(crate) type CurrentVersion = (u64, Option<String>);

/// One entry whose fate is not settled.
pub(crate) struct JournalRow {
    pub id: i64,
    pub credential: String,
    /// `None`: the credential's entry in the shared service.
    pub version: Option<u64>,
    pub pending: bool,
}

/// A pending version to make current, with what it must replace.
#[derive(Clone, Copy)]
pub(crate) struct Adoption<'a> {
    pub name: &'a str,
    pub version: u64,
    pub holder: Option<&'a str>,
    pub replacing: Replacing,
}

/// How a staged version is adopted: what it must replace, when it copies the current secret.
#[derive(Clone, Copy)]
pub(crate) enum Replacing {
    /// Whatever is current; the shared entry stays (it may belong to another database).
    Anything,
    /// Only the shared entry, which is then retired.
    Shared,
    /// Only this version, which is then retired.
    Version(u64),
}

impl SqliteStore {
    /// The namespace and the claimed path.
    pub(crate) fn installation(&self) -> Result<Installation, AppError> {
        self.connection
            .query_row(
                "SELECT namespace, claimed_path FROM installation WHERE singleton = 1",
                [],
                |row| {
                    Ok(Installation {
                        namespace: row.get(0)?,
                        claimed_path: row.get(1)?,
                    })
                },
            )
            .map_err(storage)
    }

    /// Records the path where this database's namespace lives.
    pub(crate) fn claim_path(&self, path: &str) -> Result<(), AppError> {
        self.atomically(|| {
            self.connection
                .execute(
                    "UPDATE installation SET claimed_path = ?1 WHERE singleton = 1",
                    [path],
                )
                .map(drop)
                .map_err(storage)
        })
    }

    /// The current version of a credential's secret; `None` when it is in the shared service.
    pub(crate) fn current_version(&self, name: &str) -> Result<Option<CurrentVersion>, AppError> {
        self.connection
            .query_row(
                "SELECT version, holder FROM secret_versions WHERE credential = ?1",
                [name],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?)),
            )
            .optional()
            .map_err(storage)?
            .map(|(version, holder)| Ok((to_version(version)?, holder)))
            .transpose()
    }

    /// Takes a new version number and records it as pending, committed on its own before any
    /// entry is written, so a cut always leaves a row that says what to clean.
    pub(crate) fn reserve_version(&self, name: &str, now: i64) -> Result<u64, AppError> {
        if !self.connection.is_autocommit() {
            return Err(AppError::Storage {
                detail: "a secret version must be reserved outside any transaction".to_owned(),
            });
        }
        self.atomically(|| {
            let version: i64 = self
                .connection
                .query_row(
                    "UPDATE installation SET next_version = next_version + 1
                     WHERE singleton = 1 RETURNING next_version - 1",
                    [],
                    |row| row.get(0),
                )
                .map_err(storage)?;
            self.connection
                .execute(
                    "INSERT INTO secret_journal (credential, version, state, since)
                     VALUES (?1, ?2, 'pending', ?3)",
                    params![name, version, now],
                )
                .map_err(storage)?;
            to_version(version)
        })
    }

    /// Inside the caller's transaction: makes a pending version current, retiring what it
    /// replaces; `Conflict` when the version is no longer pending for this credential or the
    /// current secret is not the one it must replace.
    pub(crate) fn adopt_version(&self, adoption: &Adoption<'_>, now: i64) -> Result<(), AppError> {
        let Adoption {
            name,
            version,
            holder,
            replacing,
        } = *adoption;
        self.atomically(|| {
            let claimed = self
                .connection
                .execute(
                    "DELETE FROM secret_journal
                     WHERE version = ?1 AND credential = ?2 AND state = 'pending'",
                    params![from_version(version)?, name],
                )
                .map_err(storage)?;
            let current = self.current_version(name)?.map(|(number, _)| number);
            let expected = match replacing {
                Replacing::Anything => true,
                Replacing::Shared => current.is_none(),
                Replacing::Version(wanted) => current == Some(wanted),
            };
            if claimed != 1 || !expected {
                return Err(AppError::Conflict);
            }
            match current {
                Some(previous) => self.journal_retired(name, Some(previous), now)?,
                None if matches!(replacing, Replacing::Shared) => {
                    self.journal_retired(name, None, now)?;
                }
                None => {}
            }
            self.connection
                .execute(
                    "INSERT INTO secret_versions (credential, version, holder) VALUES (?1, ?2, ?3)
                     ON CONFLICT (credential) DO UPDATE
                     SET version = excluded.version, holder = excluded.holder",
                    params![name, from_version(version)?, holder],
                )
                .map(drop)
                .map_err(storage)
        })
    }

    /// Inside the caller's transaction: marks the current secret of a credential for deletion,
    /// its version or else its shared entry.
    pub(crate) fn retire_current(&self, name: &str, now: i64) -> Result<(), AppError> {
        self.atomically(|| {
            let current = self.current_version(name)?.map(|(number, _)| number);
            self.journal_retired(name, current, now)?;
            self.connection
                .execute("DELETE FROM secret_versions WHERE credential = ?1", [name])
                .map(drop)
                .map_err(storage)
        })
    }

    /// Forgets a pending version whose entry is gone.
    pub(crate) fn forget_pending(&self, version: u64) -> Result<(), AppError> {
        self.connection
            .execute(
                "DELETE FROM secret_journal WHERE version = ?1 AND state = 'pending'",
                [from_version(version)?],
            )
            .map(drop)
            .map_err(storage)
    }

    /// Takes over the pending rows older than `stale_before` as retired, so a late adoption of
    /// one of them conflicts instead of pointing at an entry about to be deleted.
    pub(crate) fn retire_stale(&self, stale_before: i64) -> Result<(), AppError> {
        self.atomically(|| {
            self.connection
                .execute(
                    "UPDATE secret_journal SET state = 'retired'
                     WHERE state = 'pending' AND since < ?1",
                    [stale_before],
                )
                .map(drop)
                .map_err(storage)
        })
    }

    /// The journal, oldest first.
    pub(crate) fn journal(&self) -> Result<Vec<JournalRow>, AppError> {
        let mut statement = self
            .connection
            .prepare("SELECT id, credential, version, state FROM secret_journal ORDER BY id")
            .map_err(storage)?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .map_err(storage)?;
        rows.map(|row| {
            let (id, credential, version, state) = row.map_err(storage)?;
            Ok(JournalRow {
                id,
                credential,
                version: version.map(to_version).transpose()?,
                pending: state == "pending",
            })
        })
        .collect()
    }

    /// Deletes a settled retired row, unless its version became current again meanwhile.
    pub(crate) fn forget_retired(&self, id: i64) -> Result<(), AppError> {
        self.connection
            .execute(
                "DELETE FROM secret_journal WHERE id = ?1 AND state = 'retired'",
                [id],
            )
            .map(drop)
            .map_err(storage)
    }

    /// Whether a version is current for any credential.
    pub(crate) fn version_in_use(&self, version: u64) -> Result<bool, AppError> {
        self.connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM secret_versions WHERE version = ?1)",
                [from_version(version)?],
                |row| row.get(0),
            )
            .map_err(storage)
    }

    /// How many stored secrets are still in the shared service, and how many journal rows wait.
    pub(crate) fn version_counts(&self) -> Result<(usize, usize), AppError> {
        self.connection
            .query_row(
                "SELECT
                    (SELECT count(*) FROM credentials c WHERE c.has_secret = 1
                        AND NOT EXISTS (SELECT 1 FROM secret_versions v WHERE v.credential = c.name)),
                    (SELECT count(*) FROM secret_journal)",
                [],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
            .map_err(storage)
            .map(|(shared, waiting)| {
                (
                    usize::try_from(shared).unwrap_or(0),
                    usize::try_from(waiting).unwrap_or(0),
                )
            })
    }

    // Adds a retired row.
    fn journal_retired(&self, name: &str, version: Option<u64>, now: i64) -> Result<(), AppError> {
        let version = version.map(from_version).transpose()?;
        self.connection
            .execute(
                "INSERT INTO secret_journal (credential, version, state, since)
                 VALUES (?1, ?2, 'retired', ?3)",
                params![name, version, now],
            )
            .map(drop)
            .map_err(storage)
    }
}

// A stored version number.
fn to_version(value: i64) -> Result<u64, AppError> {
    u64::try_from(value).map_err(|_| AppError::Storage {
        detail: "a secret version is negative".to_owned(),
    })
}

// A version number for SQLite.
fn from_version(value: u64) -> Result<i64, AppError> {
    i64::try_from(value).map_err(|_| AppError::Storage {
        detail: "a secret version is too large".to_owned(),
    })
}
