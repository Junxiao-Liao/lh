use std::{
    fs, io,
    path::{Path, PathBuf},
};

use super::{
    database_files::{database_sidecars, path_with_suffix},
    roots::{
        AUTH_DATABASE, CONFIG_DATABASE, LEGACY_OFFICIAL_LOCK, LEGACY_OFFICIAL_SENTINEL,
        UserStateRoots, relocated_data_dir,
    },
    staging::{move_dir_or_copy, move_file_or_copy},
    state_error::{StateError, path_exists},
    upgrade_lock::with_upgrade_lock,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum OldItemKind {
    Database,
    File,
    Directory,
    Replaceable,
}

struct OldItem {
    kind: OldItemKind,
    source: PathBuf,
    destination: PathBuf,
}

pub(crate) fn move_old_user_state(roots: &UserStateRoots, home: &Path) -> Result<(), StateError> {
    let relocated = relocated_data_dir(roots, home);
    let items: Vec<OldItem> = relocated
        .as_deref()
        .into_iter()
        .chain([roots.data_dir()])
        .flat_map(|old_root| old_items(old_root, roots))
        .collect();
    let pending = items
        .iter()
        .map(is_pending)
        .collect::<Result<Vec<_>, _>>()?;
    if !pending.contains(&true) {
        return Ok(());
    }
    with_upgrade_lock(roots, || items.iter().try_for_each(move_item))?;
    if let Some(old_root) = relocated {
        let _ = fs::remove_dir(old_root.join("cache"));
        let _ = fs::remove_dir(old_root);
    }
    Ok(())
}

fn old_items(old_root: &Path, roots: &UserStateRoots) -> Vec<OldItem> {
    use OldItemKind::{Database, Directory, File, Replaceable};
    [
        (Database, CONFIG_DATABASE, roots.global_config_db()),
        (Database, AUTH_DATABASE, roots.auth_db()),
        (
            File,
            LEGACY_OFFICIAL_SENTINEL,
            roots.official_extensions_state_file(),
        ),
        (Directory, "extensions", roots.global_extensions_dir()),
        (
            Directory,
            "extensions-overrides",
            roots.global_extensions_overrides_dir(),
        ),
        (Directory, "skills", roots.global_skills_dir()),
        (
            Directory,
            "dynamic_workflows",
            roots.global_dynamic_workflows_dir(),
        ),
        (Directory, "themes", roots.global_themes_dir()),
        (Replaceable, "cache/sandbox", roots.sandbox_cache_dir()),
        (Replaceable, "logs", roots.logs_dir()),
        (
            Replaceable,
            LEGACY_OFFICIAL_LOCK,
            roots.official_extensions_lock_file(),
        ),
    ]
    .into_iter()
    .map(|(kind, name, destination)| OldItem {
        kind,
        source: old_root.join(name),
        destination,
    })
    .filter(|item| item.source != item.destination)
    .collect()
}

fn is_pending(item: &OldItem) -> Result<bool, StateError> {
    Ok(path_exists(&item.source)?
        && (item.kind == OldItemKind::Directory || !path_exists(&item.destination)?))
}

fn move_item(item: &OldItem) -> Result<(), StateError> {
    if !is_pending(item)? {
        return Ok(());
    }
    let OldItem {
        kind,
        source,
        destination,
    } = item;
    let moved = match kind {
        OldItemKind::Database => move_database(source, destination),
        OldItemKind::File => move_file_or_copy(source, destination),
        OldItemKind::Directory => move_directory(source, destination),
        OldItemKind::Replaceable => {
            let _ = rename_into(source, destination);
            Ok(())
        }
    };
    moved.map_err(|error| StateError::MoveUserState {
        from: source.clone(),
        to: destination.clone(),
        source: error,
    })
}

fn rename_into(source: &Path, destination: &Path) -> io::Result<()> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(source, destination)
}

fn move_database(source: &Path, destination: &Path) -> io::Result<()> {
    let sidecars: Vec<(PathBuf, PathBuf)> = database_sidecars(source)
        .into_iter()
        .zip(database_sidecars(destination))
        .filter(|(from, _)| from.exists())
        .collect();
    let moved = sidecars
        .iter()
        .try_for_each(|(from, to)| move_file_or_copy(from, to))
        .and_then(|()| move_file_or_copy(source, destination));
    if moved.is_err() {
        for (from, to) in sidecars.iter().filter(|(from, _)| !from.exists()) {
            let _ = move_file_or_copy(to, from);
        }
    }
    moved
}

fn move_directory(source: &Path, destination: &Path) -> io::Result<()> {
    if !destination.try_exists()? {
        return move_dir_or_copy(source, destination);
    }
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let from = entry.path();
        let to = destination.join(entry.file_name());
        if to.try_exists()? {
            continue;
        }
        if from.is_dir() {
            move_dir_or_copy(&from, &to)?;
        } else {
            move_file_or_copy(&from, &to)?;
        }
    }
    set_replaced_directory_aside(source)
}

fn set_replaced_directory_aside(directory: &Path) -> io::Result<()> {
    if fs::remove_dir(directory).is_ok() {
        return Ok(());
    }
    let unused_name = std::iter::once(".replaced".to_owned())
        .chain((2_u32..).map(|number| format!(".replaced-{number}")))
        .map(|suffix| path_with_suffix(directory, &suffix))
        .find(|path| !path.exists());
    unused_name.map_or(Ok(()), |path| fs::rename(directory, path))
}
