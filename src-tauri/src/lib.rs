pub mod storage;

use crate::storage::decks::{CalloutDeck, DeckStore};
use crate::storage::settings::{AppSettings, SettingsStore};
use std::sync::Mutex;
use tauri::State;

pub struct AppState {
    pub settings_store: Mutex<SettingsStore>,
    pub deck_store: Mutex<DeckStore>,
}

impl AppState {
    pub fn from_default_dirs() -> Self {
        let root = storage::default_app_data_dir();
        Self {
            settings_store: Mutex::new(SettingsStore::new(root.clone())),
            deck_store: Mutex::new(DeckStore::new(root.join("decks"))),
        }
    }
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    let store = state
        .settings_store
        .lock()
        .map_err(|_| "Settings store lock poisoned".to_string())?;
    Ok(store.load())
}

#[tauri::command]
fn save_settings(settings: AppSettings, state: State<'_, AppState>) -> Result<AppSettings, String> {
    let store = state
        .settings_store
        .lock()
        .map_err(|_| "Settings store lock poisoned".to_string())?;
    let clamped = settings.clamped();
    store.save(&clamped)?;
    Ok(clamped)
}

#[tauri::command]
fn reset_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    let store = state
        .settings_store
        .lock()
        .map_err(|_| "Settings store lock poisoned".to_string())?;
    let current = store.load();
    let reset = current.reset_configurable_preserving_license();
    store.save(&reset)?;
    Ok(reset)
}

#[tauri::command]
fn list_decks(state: State<'_, AppState>) -> Result<Vec<CalloutDeck>, String> {
    let store = state
        .deck_store
        .lock()
        .map_err(|_| "Deck store lock poisoned".to_string())?;
    Ok(store.load_all())
}

#[tauri::command]
fn save_deck(deck: CalloutDeck, state: State<'_, AppState>) -> Result<CalloutDeck, String> {
    let store = state
        .deck_store
        .lock()
        .map_err(|_| "Deck store lock poisoned".to_string())?;
    store.save_deck(deck)
}

#[tauri::command]
fn delete_deck(deck_id: String, state: State<'_, AppState>) -> Result<bool, String> {
    let store = state
        .deck_store
        .lock()
        .map_err(|_| "Deck store lock poisoned".to_string())?;
    store.delete_deck(&deck_id)
}

#[tauri::command]
fn import_deck_json(raw_json: String, state: State<'_, AppState>) -> Result<CalloutDeck, String> {
    let store = state
        .deck_store
        .lock()
        .map_err(|_| "Deck store lock poisoned".to_string())?;
    store.import_json(&raw_json)
}

#[tauri::command]
fn export_deck_json(deck_id: String, state: State<'_, AppState>) -> Result<String, String> {
    let store = state
        .deck_store
        .lock()
        .map_err(|_| "Deck store lock poisoned".to_string())?;
    store.export_json(&deck_id)
}

pub fn run() {
    tauri::Builder::default()
        .manage(AppState::from_default_dirs())
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            reset_settings,
            list_decks,
            save_deck,
            delete_deck,
            import_deck_json,
            export_deck_json,
        ])
        .run(tauri::generate_context!())
        .expect("error while running SmartCast Desktop");
}
