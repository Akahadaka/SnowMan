//! The commands the UI can call. The work itself is done in `app.rs` and below.

mod analyse;
mod app;
mod archive;
mod catalog;
mod deploy;
mod error;
mod game;
mod game_index;
mod installations;
mod library;
mod logs;
mod merge;
mod model;
mod modio;
mod option_notes;
mod pak;
mod pe;
mod profile_config;
mod proxy_loaders;
mod save_folder;
mod save_manager;
mod save_store;
mod secrets;

use app::{App, Event, SessionGame};
use error::{Context, Result};
use game::{Computer, Start};
use model::{
    AppState, CatalogPage, CatalogQuery, CatalogStatus, DeployPreview, ImportResult, LogFile,
    LogText, ModDetails, ModVersions, Settings, SharedProfilePreview, StoreId,
};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::window::Color;
use tauri::{Emitter, Manager, State, WebviewWindowBuilder, WindowEvent};

/// `base-100` of the app's themes in `tailwind.config.js`.
const DARK_BACKGROUND: Color = Color(0x1d, 0x23, 0x2a, 0xff);
const LIGHT_BACKGROUND: Color = Color(0xff, 0xff, 0xff, 0xff);

type Shared<'a> = State<'a, Arc<App>>;

/// Runs slow work away from the UI thread.
async fn background<T: Send + 'static>(
    app: &Shared<'_>,
    work: impl FnOnce(&App) -> Result<T> + Send + 'static,
) -> Result<T> {
    let app = Arc::clone(app);
    tauri::async_runtime::spawn_blocking(move || work(&app))
        .await
        .context(|| "Something went wrong inside SnowMan")?
}

#[tauri::command]
async fn get_state(app: Shared<'_>) -> Result<AppState> {
    background(&app, |a| Ok(a.state())).await
}

#[tauri::command]
async fn detect_games(app: Shared<'_>) -> Result<AppState> {
    background(&app, App::detect_games).await
}

#[tauri::command]
async fn select_installation(app: Shared<'_>, id: String) -> Result<AppState> {
    background(&app, move |a| a.select_installation(&id)).await
}

/// Also makes it the active one. A folder that is listed already is only made active.
#[tauri::command]
async fn add_installation(
    app: Shared<'_>,
    install_path: String,
    store: StoreId,
) -> Result<AppState> {
    background(&app, move |a| a.add_installation(&install_path, store)).await
}

/// For a game that the player has moved. Everything else about the installation stays.
#[tauri::command]
async fn change_installation_folder(
    app: Shared<'_>,
    id: String,
    install_path: String,
) -> Result<AppState> {
    background(&app, move |a| {
        a.change_installation_folder(&id, &install_path)
    })
    .await
}

#[tauri::command]
async fn remove_installation(app: Shared<'_>, id: String) -> Result<AppState> {
    background(&app, move |a| a.remove_installation(&id)).await
}

#[tauri::command]
async fn update_settings(app: Shared<'_>, settings: Settings) -> Result<AppState> {
    background(&app, |a| a.update_settings(settings)).await
}

#[tauri::command]
async fn create_profile(app: Shared<'_>, name: String) -> Result<AppState> {
    background(&app, move |a| {
        a.edit(|l| l.add_profile(&name, Vec::new()).map(|_| ()))
    })
    .await
}

#[tauri::command]
async fn rename_profile(app: Shared<'_>, id: String, name: String) -> Result<AppState> {
    background(&app, move |a| a.edit(|l| l.rename_profile(&id, &name))).await
}

#[tauri::command]
async fn duplicate_profile(app: Shared<'_>, id: String, name: String) -> Result<AppState> {
    background(&app, move |a| a.edit(|l| l.duplicate_profile(&id, &name))).await
}

#[tauri::command]
async fn delete_profile(app: Shared<'_>, id: String) -> Result<AppState> {
    background(&app, move |a| a.delete_profile(&id)).await
}

#[tauri::command]
async fn select_profile(app: Shared<'_>, id: String) -> Result<AppState> {
    background(&app, move |a| a.edit(|l| l.select_profile(&id))).await
}

#[tauri::command]
async fn export_profile(app: Shared<'_>, id: String) -> Result<String> {
    background(&app, move |a| a.export_profile(&id)).await
}

#[tauri::command]
async fn import_profile(app: Shared<'_>, code: String, name: String) -> Result<ImportResult> {
    background(&app, move |a| a.import_profile(&code, &name)).await
}

#[tauri::command]
async fn save_profile_file(app: Shared<'_>, id: String, path: String) -> Result<()> {
    background(&app, move |a| a.save_profile_file(&id, &path)).await
}

/// Returns the code in a profile file.
#[tauri::command]
async fn read_profile_file(app: Shared<'_>, path: PathBuf) -> Result<String> {
    background(&app, move |_| App::read_profile_file(&path)).await
}

/// The code of a profile file that was opened from Explorer, once.
#[tauri::command]
async fn take_opened_profile(app: Shared<'_>) -> Result<Option<String>> {
    background(&app, App::take_opened_profile).await
}

#[tauri::command]
async fn inspect_profile(app: Shared<'_>, code: String) -> Result<SharedProfilePreview> {
    background(&app, move |a| a.inspect_profile(&code)).await
}

#[tauri::command]
async fn set_mod_enabled(app: Shared<'_>, key: String, enabled: bool) -> Result<AppState> {
    background(&app, move |a| a.set_enabled(&key, enabled)).await
}

#[tauri::command]
async fn set_all_enabled(app: Shared<'_>, enabled: bool) -> Result<AppState> {
    background(&app, move |a| {
        a.edit(|l| {
            l.set_all_enabled(enabled);
            Ok(())
        })
    })
    .await
}

#[tauri::command]
async fn set_mod_selection(
    app: Shared<'_>,
    key: String,
    selected: Option<Vec<String>>,
) -> Result<AppState> {
    background(&app, move |a| a.set_selection(&key, selected.as_deref())).await
}

#[tauri::command]
async fn move_mod(app: Shared<'_>, key: String, to_index: usize) -> Result<AppState> {
    background(&app, move |a| a.edit(|l| l.move_mod(&key, to_index))).await
}

#[tauri::command]
async fn remove_mod(app: Shared<'_>, key: String, everywhere: bool) -> Result<AppState> {
    background(&app, move |a| a.remove_mod(&key, everywhere)).await
}

#[tauri::command]
async fn set_mod_pinned(app: Shared<'_>, key: String, pinned: bool) -> Result<AppState> {
    background(&app, move |a| a.set_pinned(&key, pinned)).await
}

#[tauri::command]
async fn mod_versions(app: Shared<'_>, modio_id: i64) -> Result<ModVersions> {
    background(&app, move |a| Ok(a.mod_versions(modio_id))).await
}

/// `version` is what the list called it.
#[tauri::command]
async fn install_version(
    app: Shared<'_>,
    modio_id: i64,
    file_id: i64,
    version: String,
) -> Result<AppState> {
    background(&app, move |a| {
        a.install_version(modio_id, file_id, &version)
    })
    .await
}

#[tauri::command]
async fn install_modio(app: Shared<'_>, modio_id: i64) -> Result<AppState> {
    background(&app, move |a| a.install_modio(modio_id)).await
}

#[tauri::command]
async fn update_all(app: Shared<'_>) -> Result<ImportResult> {
    background(&app, App::update_all).await
}

#[tauri::command]
async fn import_local(app: Shared<'_>, path: String, replace: bool) -> Result<AppState> {
    background(&app, move |a| a.import_local(&path, replace)).await
}

/// The name of the installed mod that importing this file would replace.
#[tauri::command]
async fn find_local_mod(app: Shared<'_>, path: String) -> Result<Option<String>> {
    background(&app, move |a| Ok(a.find_local_mod(&path))).await
}

#[tauri::command]
async fn import_game_mods(app: Shared<'_>) -> Result<ImportResult> {
    background(&app, App::import_game_mods).await
}

#[tauri::command]
async fn search_catalog(app: Shared<'_>, query: CatalogQuery) -> Result<CatalogPage> {
    background(&app, move |a| a.catalog.search(&query)).await
}

#[tauri::command]
async fn catalog_status(app: Shared<'_>) -> Result<CatalogStatus> {
    background(&app, |a| a.catalog.status()).await
}

#[tauri::command]
async fn sync_catalog(app: Shared<'_>) -> Result<CatalogStatus> {
    background(&app, |a| {
        a.sync_catalog()?;
        a.catalog.status()
    })
    .await
}

#[tauri::command]
async fn mod_details(app: Shared<'_>, modio_id: i64) -> Result<ModDetails> {
    background(&app, move |a| a.mod_details(modio_id)).await
}

#[tauri::command]
async fn set_api_key(app: Shared<'_>, api_key: String) -> Result<AppState> {
    background(&app, move |a| a.set_api_key(&api_key)).await
}

#[tauri::command]
async fn request_email_code(app: Shared<'_>, email: String) -> Result<()> {
    background(&app, move |a| a.request_email_code(&email)).await
}

#[tauri::command]
async fn exchange_email_code(app: Shared<'_>, email: String, code: String) -> Result<AppState> {
    background(&app, move |a| a.exchange_email_code(&email, &code)).await
}

#[tauri::command]
async fn sign_out(app: Shared<'_>) -> Result<AppState> {
    background(&app, App::sign_out).await
}

#[tauri::command]
async fn preview_deploy(app: Shared<'_>) -> Result<DeployPreview> {
    background(&app, App::preview_deploy).await
}

/// Resolves once the game has been told to start; the rest of the session arrives as events.
#[tauri::command]
async fn launch_game(app: Shared<'_>, modded: bool) -> Result<AppState> {
    let begun = background(&app, move |a| {
        let game = a.begin_session(modded)?;
        let result = start_game(&game.settings).map_err(|error| {
            a.restore("The game could not be started.")
                .err()
                .map_or(error.clone(), |problem| format!("{error} {problem}"))
        });
        Ok((game, result.map(|()| a.state())))
    })
    .await;
    match begun {
        Ok((game, result)) => {
            // Also after a failure: it ends at once unless something is left to do.
            follow(Arc::clone(&app), game, modded);
            result
        }
        Err(error) => {
            let app = Arc::clone(&app);
            std::thread::spawn(move || app.finish_failed_start());
            Err(error)
        }
    }
}

fn follow(app: Arc<App>, game: SessionGame, modded: bool) {
    std::thread::spawn(move || app.follow_game(&game, modded, false));
}

/// Has the shared Mods folder tidied once the other game is closed, if that is what is left.
fn tidy_later(app: Arc<App>) {
    std::thread::spawn(move || app.finish_waiting());
}

fn start_game(settings: &Settings) -> Result<()> {
    if let Start::Address(url) = game::how_to_start(settings) {
        return tauri_plugin_opener::open_url(url, None::<&str>)
            .context(|| "The store client could not be opened");
    }
    let folders = game::folders(&settings.install_path)?;
    std::process::Command::new(folders.exe())
        .current_dir(&folders.bin)
        .spawn()
        .map(|_| ())
        .context(|| "SnowRunner could not be started")
}

#[tauri::command]
async fn restore_game(app: Shared<'_>) -> Result<AppState> {
    let result = background(&app, |a| a.restore("")).await;
    tidy_later(Arc::clone(&app));
    result
}

#[tauri::command]
async fn forget_session(app: Shared<'_>) -> Result<AppState> {
    background(&app, App::forget_session).await
}

#[tauri::command]
async fn open_folder(app: Shared<'_>, which: String, key: Option<String>) -> Result<()> {
    background(&app, move |a| {
        let path = a.folder(&which, key.as_deref())?;
        tauri_plugin_opener::open_path(path, None::<&str>).context(|| "The folder cannot be opened")
    })
    .await
}

#[tauri::command]
async fn open_url(url: String) -> Result<()> {
    if !url.starts_with("https://") {
        return Err("Only secure web addresses can be opened.".into());
    }
    tauri_plugin_opener::open_url(url, None::<&str>).context(|| "The browser cannot be opened")
}

#[tauri::command]
async fn list_logs(app: Shared<'_>) -> Result<Vec<LogFile>> {
    background(&app, |a| Ok(a.list_logs())).await
}

#[tauri::command]
async fn read_log(app: Shared<'_>, id: String) -> Result<LogText> {
    background(&app, move |a| a.read_log(&id)).await
}

/// Selects a log in Explorer, for example to attach it to a message.
#[tauri::command]
async fn show_log(app: Shared<'_>, id: String) -> Result<()> {
    background(&app, move |a| {
        tauri_plugin_opener::reveal_item_in_dir(a.log_path(&id)?)
            .context(|| "Explorer cannot be opened")
    })
    .await
}

/// Shows Steam's downloads, where a waiting update can be started.
#[tauri::command]
async fn open_steam_downloads() -> Result<()> {
    tauri_plugin_opener::open_url("steam://nav/downloads", None::<&str>)
        .context(|| "Steam cannot be opened")
}

fn show_main_window(handle: &tauri::AppHandle) {
    if let Some(window) = handle.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Creates the window with its colour, because the web page needs a few seconds to paint the first time.
fn create_main_window(handle: &tauri::AppHandle) -> tauri::Result<()> {
    let background = if prefers_light_theme() {
        LIGHT_BACKGROUND
    } else {
        DARK_BACKGROUND
    };
    for config in &handle.config().app.windows {
        WebviewWindowBuilder::from_config(handle, config)?
            .background_color(background)
            .build()?;
    }
    Ok(())
}

/// The setting behind `prefers-color-scheme`. Tauri only knows the theme of a window that exists.
#[cfg(windows)]
fn prefers_light_theme() -> bool {
    // Windows is light when the value is missing.
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
        .and_then(|key| key.get_value::<u32, _>("AppsUseLightTheme"))
        .map_or(true, |value| value != 0)
}

#[cfg(not(windows))]
fn prefers_light_theme() -> bool {
    false
}

fn create_app(handle: &tauri::AppHandle) -> Result<Arc<App>> {
    // Lets a developer try things without touching their own mods.
    let sandbox = std::env::var_os("SNOWMAN_DATA_DIR").map(PathBuf::from);
    let service = match &sandbox {
        Some(folder) => format!("SnowMan ({})", folder.display()),
        None => "SnowMan".into(),
    };
    let data = match sandbox {
        Some(folder) => folder,
        None => handle
            .path()
            .app_data_dir()
            .context(|| "Windows has no application data folder")?,
    };
    let documents = handle.path().document_dir().unwrap_or_default();
    let events = handle.clone();
    App::new(
        data,
        documents,
        service,
        Computer::default(),
        Box::new(move |event| {
            // Fails only while the window is closing, when nobody is listening any more.
            let _ = match event {
                Event::State(state) => events.emit("state-changed", state),
                Event::Progress(progress) => events.emit("progress", progress),
                Event::ProfileOpened => events.emit("profile-opened", ()),
            };
        }),
    )
    .map(Arc::new)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Two copies would both try to change the game.
        .plugin(tauri_plugin_single_instance::init(
            |handle, arguments, folder| {
                show_main_window(handle);
                if let Some(app) = handle.try_state::<Arc<App>>() {
                    let folder = PathBuf::from(folder);
                    // The first argument is the program itself.
                    app.open_profile_file(arguments.iter().skip(1).map(|a| folder.join(a)));
                }
            },
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|tauri| {
            create_main_window(tauri.handle())?;
            let app = create_app(tauri.handle())?;
            tauri.manage(Arc::clone(&app));
            app.open_profile_file(std::env::args_os().skip(1).map(PathBuf::from));
            let updates = Arc::clone(&app);
            std::thread::spawn(move || updates.watch_game());
            let catalog = Arc::clone(&app);
            std::thread::spawn(move || catalog.refresh_old_catalog());
            std::thread::spawn(move || {
                app.finish_interrupted_session();
                app.clean_up();
                app.renew_old_plans();
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.state::<Arc<App>>().has_open_session() {
                    // SnowMan has to stay to put the game back afterwards.
                    api.prevent_close();
                    let _ = window.minimize();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            detect_games,
            select_installation,
            add_installation,
            change_installation_folder,
            remove_installation,
            update_settings,
            create_profile,
            rename_profile,
            duplicate_profile,
            delete_profile,
            select_profile,
            export_profile,
            import_profile,
            save_profile_file,
            read_profile_file,
            take_opened_profile,
            inspect_profile,
            set_mod_enabled,
            set_all_enabled,
            set_mod_selection,
            set_mod_pinned,
            mod_versions,
            install_version,
            move_mod,
            remove_mod,
            install_modio,
            update_all,
            import_local,
            find_local_mod,
            import_game_mods,
            search_catalog,
            catalog_status,
            sync_catalog,
            mod_details,
            set_api_key,
            request_email_code,
            exchange_email_code,
            sign_out,
            preview_deploy,
            launch_game,
            restore_game,
            forget_session,
            open_folder,
            open_url,
            open_steam_downloads,
            list_logs,
            read_log,
            show_log
        ])
        .run(tauri::generate_context!())
        .expect("the window could not be created");
}
