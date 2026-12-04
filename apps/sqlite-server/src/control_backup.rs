//! Local operator backups. Never accepts or discloses paths or emits backup content.
use super::*;
use std::path::PathBuf;

const RETAIN: i64 = 7;

#[cfg(unix)]
mod local {
    use super::*;
    use std::{
        fs::{self, File, Metadata, OpenOptions},
        io,
        os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
        path::Path,
    };

    #[derive(Clone)]
    pub(super) struct Vault {
        path: PathBuf,
        pub(super) id: String,
    }
    #[derive(Debug, PartialEq, Eq)]
    pub(super) enum Remove {
        RemovedOrMissing,
        Replaced,
    }
    fn identity(meta: &Metadata) -> String {
        format!("{}:{}", meta.dev(), meta.ino())
    }
    fn invalid() -> io::Error {
        io::ErrorKind::PermissionDenied.into()
    }
    impl Vault {
        pub(super) fn open(path: PathBuf) -> io::Result<Self> {
            if !path.is_absolute() || path == Path::new("/") || path.to_str().is_none() {
                return Err(invalid());
            }
            // Reject symlink aliases and noncanonical spellings. Directory is
            // pre-created by the operator with private mode; we never chmod it.
            if fs::canonicalize(&path)? != path {
                return Err(invalid());
            }
            let meta = fs::symlink_metadata(&path)?;
            let mode = meta.permissions().mode();
            if !meta.is_dir() || mode & 0o077 != 0 || mode & 0o300 != 0o300 {
                return Err(invalid());
            }
            // A different local account may not replace an ancestor of the
            // configured canonical path. Shared /tmp's sticky bit is safe.
            for parent in path.ancestors().skip(1) {
                let m = fs::symlink_metadata(parent)?;
                let mode = m.permissions().mode();
                if !m.is_dir() || (mode & 0o022 != 0 && mode & 0o1000 == 0) {
                    return Err(invalid());
                }
            }
            Ok(Self {
                path,
                id: identity(&meta),
            })
        }
        fn verify(&self) -> io::Result<()> {
            if Self::open(self.path.clone())?.id == self.id {
                Ok(())
            } else {
                Err(invalid())
            }
        }
        pub(super) fn target(&self, id: &str) -> io::Result<PathBuf> {
            if Uuid::parse_str(id).ok().is_none_or(|u| u.to_string() != id) {
                return Err(invalid());
            }
            self.verify()?;
            Ok(self.path.join(format!("velora-backup-{id}.sqlite3")))
        }
        pub(super) fn create(&self, id: &str) -> io::Result<String> {
            let path = self.target(id)?;
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)?;
            let meta = file.metadata()?;
            self.verify()?;
            Ok(identity(&meta))
        }
        fn matching(&self, id: &str, file_id: &str) -> io::Result<(PathBuf, Metadata)> {
            let path = self.target(id)?;
            let meta = fs::symlink_metadata(&path)?;
            if !meta.is_file()
                || meta.permissions().mode() & 0o077 != 0
                || identity(&meta) != file_id
            {
                return Err(invalid());
            }
            Ok((path, meta))
        }
        pub(super) fn sync(&self, id: &str, file_id: &str) -> io::Result<i64> {
            let (path, meta) = self.matching(id, file_id)?;
            let file = File::open(path)?;
            if identity(&file.metadata()?) != file_id || meta.len() == 0 {
                return Err(invalid());
            }
            file.sync_all()?;
            File::open(&self.path)?.sync_all()?;
            i64::try_from(meta.len()).map_err(|_| invalid())
        }
        pub(super) fn remove(&self, id: &str, file_id: &str) -> io::Result<Remove> {
            match self.matching(id, file_id) {
                Ok((path, _)) => {
                    fs::remove_file(path)?;
                    Ok(Remove::RemovedOrMissing)
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound && self.verify().is_ok() => {
                    Ok(Remove::RemovedOrMissing)
                }
                // Unknown IDs, symlinks, replaced files, or directory swaps
                // must never become deletion targets.
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Ok(Remove::Replaced),
                Err(e) => Err(e),
            }
        }
    }
}

#[cfg(unix)]
fn configured() -> Option<local::Vault> {
    std::env::var_os("VELORA_CONTROL_BACKUP_DIR")
        .and_then(|path| local::Vault::open(PathBuf::from(path)).ok())
}
#[cfg(unix)]
pub(crate) fn enabled() -> bool {
    configured().is_some()
}
#[cfg(not(unix))]
pub(crate) fn enabled() -> bool {
    false
}

#[cfg(unix)]
async fn enqueue_in(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &str,
    vault: &local::Vault,
) -> Api<String> {
    let recent:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM control_backups WHERE created_at>unixepoch()-3600 OR state IN ('queued','running'))")
        .fetch_one(&mut **tx).await?;
    if recent != 0 {
        return Err(conflict("backup_recent_or_busy"));
    }
    let id = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO control_backups(id,requested_by,directory_id) VALUES(?,?,?)")
        .bind(&id)
        .bind(actor)
        .bind(&vault.id)
        .execute(&mut **tx)
        .await?;
    Ok(id)
}
pub(crate) async fn enqueue(tx: &mut Transaction<'_, Sqlite>, actor: &str) -> Api<String> {
    #[cfg(unix)]
    if let Some(vault) = configured() {
        return enqueue_in(tx, actor, &vault).await;
    }
    let _ = (tx, actor);
    Err(ApiError(
        StatusCode::SERVICE_UNAVAILABLE,
        "backup_not_configured",
    ))
}

#[cfg(unix)]
async fn expire(db: &SqlitePool, vault: &local::Vault) -> Result<(), sqlx::Error> {
    // Interrupted jobs from this known directory only. Their files are cleaned
    // by the same recorded inode check as retention; untracked files are untouched.
    sqlx::query("UPDATE control_backups SET state='failed',finished_at=unixepoch(),updated_at=unixepoch(),error_class='interrupted' WHERE directory_id=? AND state='running' AND updated_at<=unixepoch()-3600")
        .bind(&vault.id).execute(db).await?;
    sqlx::query("UPDATE control_backups SET state='expired',finished_at=unixepoch(),updated_at=unixepoch(),error_class='storage_changed' WHERE directory_id<>? AND (state='queued' OR (state='running' AND updated_at<=unixepoch()-3600))")
        .bind(&vault.id).execute(db).await?;
    Ok(())
}

#[cfg(unix)]
async fn claim(db: &SqlitePool, vault: &local::Vault) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("UPDATE control_backups SET state='running',updated_at=unixepoch() WHERE id=(SELECT id FROM control_backups WHERE directory_id=? AND state='queued' ORDER BY created_at,id LIMIT 1) RETURNING id")
        .bind(&vault.id).fetch_optional(db).await
}

#[cfg(unix)]
async fn snapshot(db: &SqlitePool, vault: &local::Vault, id: &str) -> Result<i64, &'static str> {
    let (path_root, path_id) = (vault.clone(), id.to_owned());
    let (target, file_id) = tokio::task::spawn_blocking(move || {
        Ok::<_, std::io::Error>((path_root.target(&path_id)?, path_root.create(&path_id)?))
    })
    .await
    .map_err(|_| "storage_unavailable")?
    .map_err(|_| "storage_unavailable")?;
    if sqlx::query("UPDATE control_backups SET file_id=? WHERE id=? AND state='running'")
        .bind(&file_id)
        .bind(id)
        .execute(db)
        .await
        .map_err(|_| "snapshot_failed")?
        .rows_affected()
        != 1
    {
        return Err("interrupted");
    }
    let mut conn = db.acquire().await.map_err(|_| "snapshot_failed")?.detach();
    // Bound SQLite path and an independent connection. VACUUM INTO uses a
    // consistent snapshot of main while ordinary WAL-mode writes may continue.
    // Wait for the SQLite worker rather than deleting an unconfirmed live target.
    let vacuum = sqlx::query("VACUUM main INTO ?")
        .bind(target.to_str().ok_or("storage_unavailable")?)
        .execute(&mut conn);
    tokio::pin!(vacuum);
    let mut pulse = tokio::time::interval(Duration::from_secs(30));
    loop {
        tokio::select! {
            result=&mut vacuum=>{result.map_err(|_|"snapshot_failed")?;break;},
            _=pulse.tick()=>{
                if sqlx::query("UPDATE control_backups SET updated_at=unixepoch() WHERE id=? AND state='running'")
                    .bind(id).execute(db).await.is_err(){
                    tracing::warn!(event="backup_heartbeat_failed");
                }
            },
        }
    }
    let (sync_root, sync_id) = (vault.clone(), id.to_owned());
    tokio::task::spawn_blocking(move || sync_root.sync(&sync_id, &file_id))
        .await
        .map_err(|_| "storage_unavailable")?
        .map_err(|_| "storage_unavailable")
}

#[cfg(unix)]
async fn run_job(db: &SqlitePool, vault: &local::Vault, id: &str) -> Result<(), sqlx::Error> {
    let result = snapshot(db, vault, id).await;
    let (state, bytes, error) = match result {
        Ok(size) => ("ready", Some(size), None),
        Err(class) => ("failed", None, Some(class)),
    };
    sqlx::query("UPDATE control_backups SET state=?,bytes=?,error_class=?,finished_at=unixepoch(),updated_at=unixepoch() WHERE id=? AND state='running'")
        .bind(state).bind(bytes).bind(error).bind(id).execute(db).await?;
    Ok(())
}

#[cfg(unix)]
async fn clean(db: &SqlitePool, vault: &local::Vault) -> Result<bool, sqlx::Error> {
    let mut available = true;
    let candidates:Vec<(String,String,String)>=sqlx::query_as(
        "SELECT id,file_id,state FROM control_backups WHERE directory_id=?1 AND file_id IS NOT NULL AND (state='failed' OR id IN (SELECT id FROM control_backups WHERE directory_id=?1 AND state='ready' ORDER BY finished_at DESC,id DESC LIMIT -1 OFFSET ?2)) ORDER BY finished_at,id LIMIT 30"
    ).bind(&vault.id).bind(RETAIN).fetch_all(db).await?;
    for (id, file_id, prior) in candidates {
        let (clean_root, clean_id, clean_file) = (vault.clone(), id.clone(), file_id.clone());
        let cleaned =
            tokio::task::spawn_blocking(move || clean_root.remove(&clean_id, &clean_file)).await;
        let (state, class) = match cleaned {
            Ok(Ok(local::Remove::RemovedOrMissing)) if prior == "failed" => ("failed", None),
            Ok(Ok(local::Remove::RemovedOrMissing)) => ("retired", None),
            Ok(Ok(local::Remove::Replaced)) => ("unmanaged", Some("storage_changed")),
            _ => {
                available = false;
                tracing::warn!(event = "backup_cleanup_unavailable");
                continue;
            }
        };
        sqlx::query("UPDATE control_backups SET state=?,error_class=COALESCE(?,error_class),file_id=NULL,updated_at=unixepoch() WHERE id=? AND file_id=? AND state=?")
            .bind(state).bind(class).bind(&id).bind(&file_id).bind(&prior).execute(db).await?;
    }
    // Refuse to grow retention further if stale snapshots cannot be removed.
    Ok(available)
}

pub(crate) fn spawn(db: SqlitePool) {
    #[cfg(unix)]
    if let Some(vault) = configured() {
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(5));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                let step = async {
                    expire(&db, &vault).await?;
                    if !clean(&db, &vault).await? {
                        sqlx::query("UPDATE control_backups SET state='failed',finished_at=unixepoch(),updated_at=unixepoch(),error_class='retention_unavailable' WHERE directory_id=? AND state='queued'")
                            .bind(&vault.id).execute(&db).await?;
                        return Ok::<(),sqlx::Error>(());
                    }
                    if let Some(id) = claim(&db, &vault).await? {
                        run_job(&db, &vault, &id).await?;
                    }
                    Ok::<(), sqlx::Error>(())
                }
                .await;
                if step.is_err() {
                    tracing::warn!(event = "backup_worker_failed");
                }
            }
        });
        return;
    }
    let _ = db;
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{DirBuilderExt, PermissionsExt, symlink},
    };
    async fn fixture() -> (PathBuf, local::Vault, SqlitePool, String) {
        let dir = std::env::temp_dir().join(format!("velora-backup-test-{}", Uuid::new_v4()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let storage = dir.join("snapshots");
        fs::DirBuilder::new().mode(0o700).create(&storage).unwrap();
        let vault = local::Vault::open(storage).unwrap();
        let db = core::open(&dir.join("source.sqlite3")).await.unwrap();
        let account = core::register(&db, "backup_fixture", "$argon2id$fixture", &[87; 32])
            .await
            .unwrap();
        (dir, vault, db, account.user_id)
    }
    #[tokio::test]
    async fn backup_has_committed_fixture_and_rejects_duplicate_or_non_private_paths() {
        let (dir, vault, db, owner) = fixture().await;
        assert!(
            local::Vault::open(
                dir.join("../")
                    .join(dir.file_name().unwrap())
                    .join("snapshots")
            )
            .is_err()
        );
        let alias = dir.join("alias");
        symlink(dir.join("snapshots"), &alias).unwrap();
        assert!(local::Vault::open(alias).is_err());
        let shared = dir.join("shared");
        fs::DirBuilder::new().mode(0o755).create(&shared).unwrap();
        assert!(local::Vault::open(shared).is_err());
        let mut tx = db.begin().await.unwrap();
        let id = enqueue_in(&mut tx, &owner, &vault).await.unwrap();
        assert!(enqueue_in(&mut tx, &owner, &vault).await.is_err());
        tx.commit().await.unwrap();
        let (a, b) = tokio::join!(claim(&db, &vault), claim(&db, &vault));
        let (a, b) = (a.unwrap(), b.unwrap());
        assert_ne!(a.is_some(), b.is_some());
        assert_eq!(a.or(b).as_deref(), Some(id.as_str()));
        run_job(&db, &vault, &id).await.unwrap();
        let (state, bytes): (String, Option<i64>) =
            sqlx::query_as("SELECT state,bytes FROM control_backups WHERE id=?")
                .bind(&id)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(state, "ready");
        assert!(bytes.unwrap_or(0) > 0);
        let path = vault.target(&id).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let copy = sqlx::SqlitePool::connect_with(
            sqlx::sqlite::SqliteConnectOptions::new()
                .filename(path)
                .read_only(true),
        )
        .await
        .unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, String>("PRAGMA quick_check")
                .fetch_one(&copy)
                .await
                .unwrap(),
            "ok"
        );
        assert_eq!(
            sqlx::query_scalar::<_, String>("SELECT username FROM users WHERE id=?")
                .bind(owner)
                .fetch_one(&copy)
                .await
                .unwrap(),
            "backup_fixture"
        );
        copy.close().await;
        db.close().await;
        fs::remove_dir_all(dir).unwrap();
    }
    #[tokio::test]
    async fn retention_removes_only_recorded_job_files_and_leaves_replacements() {
        let (dir, vault, db, owner) = fixture().await;
        let unrelated = dir.join("snapshots").join("operator-data");
        fs::write(&unrelated, b"unchanged").unwrap();
        let mut sample = Vec::new();
        for offset in 0..10i64 {
            let id = Uuid::new_v4().to_string();
            let identity = vault.create(&id).unwrap();
            let target = vault.target(&id).unwrap();
            fs::write(&target, b"sample").unwrap();
            sqlx::query("INSERT INTO control_backups(id,requested_by,directory_id,file_id,state,finished_at,bytes) VALUES(?,?,?,?,'ready',unixepoch()+?,6)")
                .bind(&id).bind(&owner).bind(&vault.id).bind(&identity).bind(offset).execute(&db).await.unwrap();
            sample.push((id, target));
        }
        let retained_old = sample[1].1.with_extension("archive");
        fs::rename(&sample[1].1, &retained_old).unwrap();
        symlink(&unrelated, &sample[1].1).unwrap();
        clean(&db, &vault).await.unwrap();
        assert!(!sample[0].1.exists());
        assert!(
            fs::symlink_metadata(&sample[1].1)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(!sample[2].1.exists());
        for (_, path) in &sample[3..] {
            assert!(path.exists());
        }
        assert_eq!(fs::read(unrelated).unwrap(), b"unchanged");
        assert_eq!(fs::read(retained_old).unwrap(), b"sample");
        let replaced: String = sqlx::query_scalar("SELECT state FROM control_backups WHERE id=?")
            .bind(&sample[1].0)
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(replaced, "unmanaged");
        db.close().await;
        fs::remove_dir_all(dir).unwrap();
    }
}
