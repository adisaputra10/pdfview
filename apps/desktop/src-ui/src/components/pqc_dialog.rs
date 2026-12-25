//! "Protect PDF (PQC)": make a key pair, protect a PDF for a recipient, and
//! open a protected `.pbq` file. The AES-256 password tool is separate.

use crate::icons::*;
use crate::tauri_api;
use leptos::prelude::*;

/// Shared so tool lists anywhere can open the dialog. Holds the path and the
/// display name of the PDF to pre-select, or empty strings. The path of an open
/// document may be a working copy, so the name is kept apart.
#[derive(Clone, Copy)]
pub struct PqcDialogState(pub RwSignal<Option<(String, String)>>);

/// Call once from the root component.
pub fn provide_pqc_dialog() -> PqcDialogState {
    let state = PqcDialogState(RwSignal::new(None));
    provide_context(state);
    state
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Protect,
    Open,
    NewKey,
}

const PUBLIC_EXT: &str = "pbqpub";
const PRIVATE_EXT: &str = "pbqkey";
const SEALED_EXT: &str = "pbq";

fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_string()
}

fn stem(path: &str) -> String {
    let name = file_name(path);
    name.rsplit_once('.')
        .map_or(name.clone(), |(s, _)| s.to_string())
}

#[component]
pub fn PqcDialog(on_open_pdf: Callback<String>) -> impl IntoView {
    let state = expect_context::<PqcDialogState>();
    view! {
        <Show when=move || state.0.with(Option::is_some)>
            <Dialog on_open_pdf=on_open_pdf initial=state.0.get_untracked().unwrap_or_default() />
        </Show>
    }
}

/// Built anew on each opening, so no password outlives the dialog.
#[component]
fn Dialog(on_open_pdf: Callback<String>, initial: (String, String)) -> impl IntoView {
    let state = expect_context::<PqcDialogState>();
    let (tab, set_tab) = signal(Tab::Protect);
    let (note, set_note) = signal(String::new());
    let (busy, set_busy) = signal(false);

    let (input, set_input) = signal(initial.0.clone());
    // Name to show while the pre-selected document is still the chosen one.
    let input_name = move |path: String| {
        if path == initial.0 && !initial.1.is_empty() {
            initial.1.clone()
        } else {
            file_name(&path)
        }
    };
    let input_name = StoredValue::new(input_name);
    let (public_key, set_public_key) = signal(String::new());
    let (recipient, set_recipient) = signal(String::new());
    let (sealed, set_sealed) = signal(String::new());
    let (private_key, set_private_key) = signal(String::new());
    let (password, set_password) = signal(String::new());
    let (name, set_name) = signal(String::new());
    let (new_password, set_new_password) = signal(String::new());
    let (repeat, set_repeat) = signal(String::new());

    let close = move || state.0.set(None);

    let pick = move |filter: &'static str, ext: &'static str, target: WriteSignal<String>| {
        wasm_bindgen_futures::spawn_local(async move {
            if let Some(path) = tauri_api::pick_file(filter, ext).await {
                target.try_set(path);
                set_note.try_set(String::new());
            }
        });
    };

    let pick_public = move |_| {
        wasm_bindgen_futures::spawn_local(async move {
            let Some(path) = tauri_api::pick_file("Paperbat public key", PUBLIC_EXT).await else {
                return;
            };
            match tauri_api::pqc_key_info(&path).await {
                Ok(info) => {
                    set_public_key.try_set(path);
                    set_recipient
                        .try_set(format!("{} · sidik jari {}", info.name, info.fingerprint));
                    set_note.try_set(String::new());
                }
                Err(err) => {
                    set_public_key.try_set(String::new());
                    set_recipient.try_set(String::new());
                    set_note.try_set(err);
                }
            }
        });
    };

    let protect = move |_| {
        let (input, key) = (input.get_untracked(), public_key.get_untracked());
        wasm_bindgen_futures::spawn_local(async move {
            let default = format!(
                "{}.{SEALED_EXT}",
                stem(&input_name.with_value(|f| f(input.clone())))
            );
            let Some(output) =
                tauri_api::pick_save_with_ext(&default, "Paperbat protected file", SEALED_EXT)
                    .await
            else {
                return;
            };
            set_busy.try_set(true);
            let message = match tauri_api::pqc_seal(&input, &key, &output).await {
                Ok(()) => format!("Tersimpan: {output}"),
                Err(err) => err,
            };
            set_note.try_set(message);
            set_busy.try_set(false);
        });
    };

    let open_sealed = move |_| {
        let (input, key, pass) = (
            sealed.get_untracked(),
            private_key.get_untracked(),
            password.get_untracked(),
        );
        wasm_bindgen_futures::spawn_local(async move {
            let default = format!("{}.pdf", stem(&input));
            let Some(output) = tauri_api::pick_save_pdf(&default).await else {
                return;
            };
            set_busy.try_set(true);
            set_note.try_set("Membuka…".to_string());
            match tauri_api::pqc_open(&input, &key, &pass, &output).await {
                Ok(()) => {
                    state.0.try_set(None);
                    on_open_pdf.run(output);
                }
                Err(err) => {
                    set_note.try_set(err);
                    set_busy.try_set(false);
                }
            }
        });
    };

    let create_key = move |_| {
        let (owner, pass) = (name.get_untracked(), new_password.get_untracked());
        if pass != repeat.get_untracked() {
            set_note.set("Kedua password tidak sama.".to_string());
            return;
        }
        wasm_bindgen_futures::spawn_local(async move {
            let base = owner.trim().to_string();
            let Some(private_path) = tauri_api::pick_save_with_ext(
                &format!("{base}.{PRIVATE_EXT}"),
                "Paperbat private key (keep secret)",
                PRIVATE_EXT,
            )
            .await
            else {
                return;
            };
            let Some(public_path) = tauri_api::pick_save_with_ext(
                &format!("{base}.{PUBLIC_EXT}"),
                "Paperbat public key (may be shared)",
                PUBLIC_EXT,
            )
            .await
            else {
                return;
            };
            set_busy.try_set(true);
            set_note.try_set("Membuat kunci…".to_string());
            match tauri_api::pqc_new_key(&owner, &pass, &public_path, &private_path).await {
                Ok(fingerprint) => {
                    set_new_password.try_set(String::new());
                    set_repeat.try_set(String::new());
                    set_note.try_set(format!(
                        "Kunci dibuat. Sidik jari: {fingerprint}\nBagikan hanya file .{PUBLIC_EXT}. Simpan file .{PRIVATE_EXT} dan passwordnya baik-baik."
                    ));
                }
                Err(err) => {
                    set_note.try_set(err);
                }
            }
            set_busy.try_set(false);
        });
    };

    let tab_button = move |this: Tab, label: &'static str| {
        view! {
            <button
                type="button"
                class=move || if tab.get() == this { "btn btn-sm btn-primary" } else { "btn btn-sm" }
                on:click=move |_| {
                    set_tab.set(this);
                    set_note.set(String::new());
                }
            >
                {label}
            </button>
        }
    };
    // A labelled "choose a file" row.
    let chooser = move |label: &'static str, path: ReadSignal<String>, on_pick: Callback<()>| {
        let shown = move || input_name.with_value(|f| f(path.get()));
        view! {
            <div style="display:flex;gap:8px;align-items:center">
                <button type="button" class="btn btn-sm" style="flex-shrink:0" on:click=move |_| on_pick.run(())>
                    {label}
                </button>
                <span style="font-size:12.5px;color:var(--text-muted);overflow:hidden;text-overflow:ellipsis;white-space:nowrap" title=move || path.get()>
                    {move || if path.with(String::is_empty) { "belum dipilih".to_string() } else { shown() }}
                </span>
            </div>
        }
    };
    let secret = |label: &'static str, value: ReadSignal<String>, set: WriteSignal<String>| {
        view! {
            <input
                type="password"
                class="input"
                aria-label=label
                placeholder=label
                autocomplete="off"
                prop:value=move || value.get()
                on:input=move |ev| set.set(event_target_value(&ev))
            />
        }
    };

    view! {
        <div class="modal-backdrop" on:click=move |_| close()>
            <div
                class="modal"
                role="dialog"
                aria-label="Protect PDF (PQC)"
                style="max-width:520px;width:92%;display:flex;flex-direction:column;gap:12px"
                on:click=move |e| e.stop_propagation()
            >
                <div style="display:flex;justify-content:space-between;align-items:center">
                    <strong style="color:var(--text)">"Protect PDF (PQC)"</strong>
                    <button type="button" class="mini-btn" aria-label="Close" on:click=move |_| close()>
                        {svg_icon(IC_X, 15, "currentColor")}
                    </button>
                </div>
                <p style="font-size:12px;color:var(--text-muted);margin:0">
                    "ML-KEM-768 + X25519 dengan AES-256. Hasilnya file .pbq yang hanya bisa dibuka Paperbat oleh pemilik kunci privat."
                </p>
                <div style="display:flex;gap:6px;flex-wrap:wrap">
                    {tab_button(Tab::Protect, "Lindungi PDF")}
                    {tab_button(Tab::Open, "Buka .pbq")}
                    {tab_button(Tab::NewKey, "Buat kunci")}
                </div>

                <Show when=move || tab.get() == Tab::Protect>
                    <div style="display:flex;flex-direction:column;gap:10px">
                        {chooser("Pilih PDF…", input, Callback::new(move |()| pick("PDF Documents", "pdf", set_input)))}
                        {chooser("Kunci publik penerima…", public_key, Callback::new(move |()| pick_public(())))}
                        <Show when=move || !recipient.with(String::is_empty)>
                            <p style="font-size:12px;color:var(--text);margin:0">
                                {move || recipient.get()}
                                <br />
                                <span style="color:var(--text-muted)">"Cocokkan sidik jari ini dengan penerima sebelum mengirim."</span>
                            </p>
                        </Show>
                        <button
                            type="button"
                            class="btn btn-primary"
                            disabled=move || busy.get() || input.with(String::is_empty) || public_key.with(String::is_empty)
                            on:click=protect
                        >
                            "Lindungi & Simpan…"
                        </button>
                    </div>
                </Show>

                <Show when=move || tab.get() == Tab::Open>
                    <div style="display:flex;flex-direction:column;gap:10px">
                        {chooser("Pilih file .pbq…", sealed, Callback::new(move |()| pick("Paperbat protected file", SEALED_EXT, set_sealed)))}
                        {chooser("Kunci privat Anda…", private_key, Callback::new(move |()| pick("Paperbat private key", PRIVATE_EXT, set_private_key)))}
                        {secret("Password kunci privat", password, set_password)}
                        <button
                            type="button"
                            class="btn btn-primary"
                            disabled=move || busy.get() || sealed.with(String::is_empty) || private_key.with(String::is_empty) || password.with(String::is_empty)
                            on:click=open_sealed
                        >
                            "Buka & Simpan PDF…"
                        </button>
                    </div>
                </Show>

                <Show when=move || tab.get() == Tab::NewKey>
                    <div style="display:flex;flex-direction:column;gap:10px">
                        <input
                            type="text"
                            class="input"
                            aria-label="Nama pemilik kunci"
                            placeholder="Nama pemilik kunci"
                            prop:value=move || name.get()
                            on:input=move |ev| set_name.set(event_target_value(&ev))
                        />
                        {secret("Password (minimal 10 karakter)", new_password, set_new_password)}
                        {secret("Ulangi password", repeat, set_repeat)}
                        <p style="font-size:12px;color:var(--crimson-text);margin:0">
                            "Kalau kunci privat atau passwordnya hilang, file yang dilindungi tidak bisa dipulihkan. Jangan menimpa kunci lama yang masih dipakai."
                        </p>
                        <button
                            type="button"
                            class="btn btn-primary"
                            disabled=move || busy.get() || name.with(|n| n.trim().is_empty()) || new_password.with(|p| p.chars().count() < 10)
                            on:click=create_key
                        >
                            "Buat & Simpan kunci…"
                        </button>
                    </div>
                </Show>

                <Show when=move || !note.get().is_empty()>
                    <p role="status" style="font-size:12.5px;color:var(--text);margin:0;white-space:pre-wrap;overflow-wrap:anywhere">
                        {move || note.get()}
                    </p>
                </Show>
            </div>
        </div>
    }
}
