//! Read-only chat about the documents of a PDF Space, through an OpenAI-compatible server.

use crate::components::document_studio::copy_to_clipboard;
use crate::components::markdown::Markdown;
use crate::i18n::use_i18n;
use crate::icons::*;
use crate::tauri_api::{
    self, ChatMessage, ChatSource, ResearchRequest, Study, storage_get, storage_set,
};
use leptos::prelude::*;

const URL_KEY: &str = "paperbat.llm.url";
const MODEL_KEY: &str = "paperbat.llm.model";
const URL_EXAMPLE: &str = "https://your-server/v1";

#[derive(Debug, Clone, PartialEq)]
struct Turn {
    conversation: String,
    question: String,
    answer: Result<String, String>,
    sources: Vec<ChatSource>,
}

/// Shared by every chat panel while the app runs. Conversations are never
/// written to disk, and a key only when the user saves it.
#[derive(Clone, Copy)]
pub struct ChatState {
    url: RwSignal<String>,
    model: RwSignal<String>,
    api_key: RwSignal<String>,
    turns: RwSignal<Vec<Turn>>,
    /// Bumped after a sign-in or sign-out so every panel checks again.
    auth_changed: RwSignal<u32>,
}

/// Call once from the root component.
pub fn provide_chat_state() {
    let state = ChatState {
        url: RwSignal::new(storage_get(URL_KEY).unwrap_or_default()),
        model: RwSignal::new(storage_get(MODEL_KEY).unwrap_or_default()),
        api_key: RwSignal::new(String::new()),
        turns: RwSignal::new(Vec::new()),
        auth_changed: RwSignal::new(0),
    };
    Effect::new(move |_| storage_set(URL_KEY, &state.url.get()));
    Effect::new(move |_| storage_set(MODEL_KEY, &state.model.get()));
    provide_context(state);
}

/// (skill id, button label) for one document.
const FILE_SKILLS: [(&str, &str); 5] = [
    ("background", "Latar belakang"),
    ("methods", "Metode"),
    ("results", "Hasil"),
    ("gaps", "Gap & riset lanjutan"),
    ("all", "Ekstraksi lengkap"),
];
/// (skill id, button label) for several documents.
const REVIEW_SKILLS: [(&str, &str); 3] = [
    ("review", "Review biasa"),
    ("scoping", "Scoping review"),
    ("slr", "SLR"),
];

const CLAUDE_URL: &str = "https://api.anthropic.com/v1";
const OPENAI_URL: &str = "https://api.openai.com/v1";
const CLAUDE_MODEL: &str = "claude-opus-5-6";

/// Not a web address: tells the app to use the installed Codex program.
const CODEX_URL: &str = "codex://cli";

/// Numbers written as `[1]` or `[1, 3]` in an answer.
fn cited(answer: &str) -> Vec<u32> {
    answer
        .split('[')
        .skip(1)
        .filter_map(|part| part.split_once(']'))
        .flat_map(|(inside, _)| inside.split(','))
        .filter_map(|number| number.trim().parse().ok())
        .collect()
}

/// Only the sources the answer cites; all of them when it cites none.
fn shown_sources(answer: &str, sources: Vec<ChatSource>) -> Vec<ChatSource> {
    let numbers = cited(answer);
    if !sources.iter().any(|s| numbers.contains(&s.number)) {
        return sources;
    }
    sources
        .into_iter()
        .filter(|s| numbers.contains(&s.number))
        .collect()
}

fn provider_of(url: &str) -> &'static str {
    if url == CODEX_URL {
        "codex"
    } else if url.starts_with("https://api.anthropic.com") {
        "claude"
    } else if url.starts_with("https://api.openai.com") {
        "openai"
    } else {
        "other"
    }
}

fn is_local(url: &str) -> bool {
    let rest = url.split_once("://").map_or("", |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => host.split(':').next().unwrap_or(""),
    };
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1"
}

/// Side panel to ask about one file.
#[component]
pub fn FileChatPanel(
    /// The file the user opened; its conversation follows it between views.
    conversation: Signal<String>,
    /// File to read, which may be a working copy with applied edits.
    path: Signal<String>,
    name: Signal<String>,
    on_source: Callback<(String, u32)>,
    on_close: Callback<()>,
) -> impl IntoView {
    view! {
        <aside
            aria-label="Chat about this file"
            style="position:fixed;top:96px;right:8px;bottom:36px;width:min(460px,calc(100% - 16px));z-index:60;overflow:auto;background:var(--bg-card);border:1px solid var(--border-strong);box-shadow:0 12px 40px rgba(0,0,0,0.45);border-radius:14px"
        >
            <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;padding:10px 14px;position:sticky;top:0;z-index:2;background:var(--bg-card);border-bottom:1px solid var(--border-subtle)">
                <strong style="color:var(--text);min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">
                    {move || name.get()}
                </strong>
                <button type="button" class="mini-btn" aria-label="Close chat" on:click=move |_| on_close.run(())>
                    {svg_icon(IC_X, 15, "currentColor")}
                </button>
            </div>
            <DocChat
                conversation=conversation
                paths=Signal::derive(move || vec![path.get()])
                names=Signal::derive(move || vec![name.get()])
                on_source=on_source
                title="Ask about this file"
            />
        </aside>
    }
}

#[component]
pub fn DocChat(
    /// Turns with the same id form one conversation.
    conversation: Signal<String>,
    paths: Signal<Vec<String>>,
    /// Display names matching `paths`.
    names: Signal<Vec<String>>,
    /// Called with the file and page of a clicked source.
    on_source: Callback<(String, u32)>,
    title: &'static str,
) -> impl IntoView {
    let i18n = use_i18n();
    let state = expect_context::<ChatState>();
    let (url, model, api_key, turns) = (state.url, state.model, state.api_key, state.turns);
    let (models, set_models) = signal::<Vec<String>>(Vec::new());
    let (question, set_question) = signal(String::new());
    let (note, set_note) = signal(String::new());
    let (busy, set_busy) = signal(false);
    let needs_setup = url.get_untracked().trim().is_empty() || model.get_untracked().is_empty();
    let (language, set_language) = signal("Indonesian".to_string());

    // Read whole documents; for several files, one at a time, then the review.
    let run_skill = move |kind: &'static str, label: &'static str| {
        let files = paths.get_untracked();
        let labels = names.get_untracked();
        if files.is_empty() || busy.get_untracked() {
            return;
        }
        let is_review = REVIEW_SKILLS.iter().any(|(id, _)| *id == kind);
        let conversation_id = conversation.get_untracked();
        let focus = question.get_untracked().trim().to_string();
        let mut request = ResearchRequest {
            base_url: url.get_untracked(),
            api_key: api_key.get_untracked(),
            model: model.get_untracked(),
            language: language.get_untracked(),
            focus: focus.clone(),
            kind: if is_review {
                "all".to_string()
            } else {
                kind.to_string()
            },
        };
        set_busy.set(true);
        set_note.set("Reading documents…".to_string());
        wasm_bindgen_futures::spawn_local(async move {
            let total = files.len();
            let mut studies = Vec::new();
            let mut skipped = Vec::new();
            for (i, path) in files.iter().enumerate() {
                let name = labels.get(i).cloned().unwrap_or_else(|| path.clone());
                set_note.try_set(format!("{label}: reading {} of {total} — {name}", i + 1));
                match tauri_api::research_study(&request, path, &name).await {
                    Ok(notes) => studies.push(Study { name, notes }),
                    Err(err) => skipped.push(format!("{name}: {err}")),
                }
                // A wrong address or key would fail every file the same way.
                if studies.is_empty() && skipped.len() >= 2 {
                    break;
                }
            }
            let result = if studies.is_empty() {
                Err(skipped.join("\n"))
            } else if is_review {
                set_note.try_set(format!("{label}: writing from {} file(s)…", studies.len()));
                request.kind = kind.to_string();
                tauri_api::research_review(&request, &studies).await
            } else {
                Ok(studies.remove(0).notes)
            };
            let answer = result.map(|mut text| {
                if !skipped.is_empty() {
                    text.push_str(&format!("\n\nTidak ikut dibaca:\n{}", skipped.join("\n")));
                }
                text
            });
            let title = if focus.is_empty() {
                label.to_string()
            } else {
                format!("{label} — {focus}")
            };
            let turn = Turn {
                conversation: conversation_id,
                question: title,
                answer,
                sources: Vec::new(),
            };
            turns.try_update(|list| list.push(turn));
            set_note.try_set(String::new());
            set_busy.try_set(false);
        });
    };

    // Only Claude and Codex have a browser sign-in.
    let provider = Memo::new(move |_| url.with(|u| provider_of(u)));
    let has_sign_in = move || matches!(provider.get(), "claude" | "codex");
    let (signed_in, set_signed_in) = signal::<Option<bool>>(None);
    let (confirm_logout, set_confirm_logout) = signal(false);
    Effect::new(move |_| {
        state.auth_changed.get();
        let service = provider.get();
        set_signed_in.set(None);
        set_confirm_logout.set(false);
        if matches!(service, "claude" | "codex") {
            wasm_bindgen_futures::spawn_local(async move {
                let found = tauri_api::auth_status(service).await;
                // The user may have switched services meanwhile.
                if provider.try_get_untracked() == Some(service) {
                    set_signed_in.try_set(Some(found));
                }
            });
        }
    });

    let sign_out = move |_| {
        let service = provider.get_untracked();
        set_confirm_logout.set(false);
        set_busy.set(true);
        set_note.set("Logging out…".to_string());
        wasm_bindgen_futures::spawn_local(async move {
            let message = match tauri_api::auth_logout(service).await {
                Ok(()) => "Sudah logout.".to_string(),
                Err(err) => err,
            };
            state.auth_changed.try_update(|n| *n += 1);
            set_note.try_set(message);
            set_busy.try_set(false);
        });
    };

    // Whether a key is kept for the address shown.
    let (key_saved, set_key_saved) = signal(false);
    Effect::new(move |_| {
        state.auth_changed.get();
        let address = url.get();
        set_key_saved.set(false);
        if address.starts_with("http") {
            wasm_bindgen_futures::spawn_local(async move {
                let found = tauri_api::key_saved(&address).await;
                if url.try_get_untracked() == Some(address) {
                    set_key_saved.try_set(found);
                }
            });
        }
    });

    let save_key = move |_| {
        let (address, key) = (url.get_untracked(), api_key.get_untracked());
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::key_save(&address, &key).await {
                Ok(()) => {
                    api_key.try_set(String::new());
                    set_note.try_set("API key tersimpan.".to_string());
                }
                Err(err) => {
                    set_note.try_set(err);
                }
            }
            state.auth_changed.try_update(|n| *n += 1);
        });
    };

    let forget_key = move |_| {
        let address = url.get_untracked();
        wasm_bindgen_futures::spawn_local(async move {
            let message = match tauri_api::key_delete(&address).await {
                Ok(()) => "API key dihapus.".to_string(),
                Err(err) => err,
            };
            set_note.try_set(message);
            state.auth_changed.try_update(|n| *n += 1);
        });
    };

    let choose_provider = move |provider: String| {
        let (address, name) = match provider.as_str() {
            "claude" => (CLAUDE_URL, CLAUDE_MODEL),
            "openai" => (OPENAI_URL, ""),
            "codex" => (CODEX_URL, ""),
            _ => ("", ""),
        };
        url.set(address.to_string());
        model.set(name.to_string());
        // A key belongs to one service; never send it to another.
        api_key.set(String::new());
        set_models.set(Vec::new());
        set_note.set(String::new());
    };

    let sign_in = move |_| {
        let (command, service) = if provider_of(&url.get_untracked()) == "codex" {
            ("cmd_codex_login", "Codex")
        } else {
            ("cmd_claude_login", "Claude")
        };
        set_busy.set(true);
        set_note.set("Finish signing in in your browser…".to_string());
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::browser_login(command).await {
                Ok(()) => {
                    // An API key would take priority over the sign-in.
                    api_key.try_set(String::new());
                    set_note.try_set(format!("Signed in to {service}."));
                    state.auth_changed.try_update(|n| *n += 1);
                }
                Err(err) => {
                    set_note.try_set(err);
                }
            }
            set_busy.try_set(false);
        });
    };

    let test_connection = move |_| {
        set_busy.set(true);
        set_note.set("Connecting…".to_string());
        let (url, key) = (url.get_untracked(), api_key.get_untracked());
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::llm_models(&url, &key).await {
                Ok(list) => {
                    set_note.try_set(if list.is_empty() {
                        "Connected.".to_string()
                    } else {
                        format!("Connected. {} model(s) available.", list.len())
                    });
                    // OpenAI also lists models that cannot chat: let the user pick.
                    if provider_of(&url) != "openai"
                        && model.try_get_untracked().is_some_and(|m| m.is_empty())
                        && let Some(first) = list.first()
                    {
                        model.try_set(first.clone());
                    }
                    set_models.try_set(list);
                }
                Err(err) => {
                    set_note.try_set(err);
                }
            }
            set_busy.try_set(false);
        });
    };

    let prepare = move |_| {
        set_busy.set(true);
        set_note.set("Preparing documents…".to_string());
        let files = paths.get_untracked();
        wasm_bindgen_futures::spawn_local(async move {
            let text = match tauri_api::prepare_chunks(&files).await {
                Ok(done) => {
                    let total: usize = done.files.iter().map(|f| f.chunks).sum();
                    let mut text = format!(
                        "{total} passage(s) from {} file(s), saved temporarily in {}",
                        done.files.len(),
                        done.folder
                    );
                    for file in done.files {
                        if let Some(err) = file.error {
                            text.push_str(&format!("\n{}: {err}", file.name));
                        }
                    }
                    text
                }
                Err(err) => err,
            };
            set_note.try_set(text);
            set_busy.try_set(false);
        });
    };

    let ask = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let text = question.get_untracked().trim().to_string();
        let files = paths.get_untracked();
        if text.is_empty() || files.is_empty() || busy.get_untracked() {
            return;
        }
        let conversation_id = conversation.get_untracked();
        let labels = names.get_untracked();
        let history: Vec<ChatMessage> = turns.with_untracked(|list| {
            list.iter()
                .filter(|t| t.conversation == conversation_id)
                .filter_map(|t| t.answer.as_ref().ok().map(|a| (t, a)))
                .flat_map(|(t, a)| {
                    [
                        ChatMessage::new("user", &t.question),
                        ChatMessage::new("assistant", a),
                    ]
                })
                .collect()
        });
        let (url, key, model) = (
            url.get_untracked(),
            api_key.get_untracked(),
            model.get_untracked(),
        );
        set_busy.set(true);
        set_note.set("Waiting for the model…".to_string());
        wasm_bindgen_futures::spawn_local(async move {
            let reply =
                tauri_api::ask_documents(&url, &key, &model, &text, &files, &labels, &history)
                    .await;
            let (answer, sources) = match reply {
                Ok(reply) => (Ok(reply.answer), reply.sources),
                Err(err) => (Err(err), Vec::new()),
            };
            let turn = Turn {
                conversation: conversation_id,
                question: text,
                answer,
                sources,
            };
            // App-level state: kept even if this panel was closed meanwhile.
            turns.try_update(|list| list.push(turn));
            set_question.try_set(String::new());
            set_note.try_set(String::new());
            set_busy.try_set(false);
        });
    };

    view! {
        <section class="home-panel" style="margin-top:16px">
            <div class="home-panel-header">
                <div>
                    <h2>{title}</h2>
                    <p class="home-panel-sub">
                        {move || i18n.t("chat.subtitle", "The AI only reads. It cannot change your files.")}
                    </p>
                </div>
                <button
                    type="button"
                    class="btn btn-sm"
                    disabled=move || busy.get() || paths.get().is_empty()
                    on:click=prepare
                >
                    {svg_icon(IC_LAYERS, 13, "currentColor")}
                    <span>{move || i18n.t("chat.prepare", "Prepare documents")}</span>
                </button>
            </div>

            <details open=needs_setup>
                <summary style="cursor:pointer;font-size:12.5px;color:var(--text-muted);margin-bottom:8px">
                    {move || i18n.t("chat.settings", "AI server settings")}
                </summary>
            <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center">
                <select
                    class="input"
                    aria-label="AI service"
                    style="width:auto"
                    prop:value=move || url.with(|u| provider_of(u))
                    on:change=move |ev| choose_provider(event_target_value(&ev))
                >
                    <option value="claude">"Claude (Anthropic)"</option>
                    <option value="codex">"Codex (login ChatGPT)"</option>
                    <option value="openai">"ChatGPT / Codex (API key OpenAI)"</option>
                    <option value="other">"Server lain (OpenAI-compatible)"</option>
                </select>
                <input
                    type="text"
                    class="input"
                    aria-label="Base URL"
                    hidden=move || url.with(|u| u == CODEX_URL)
                    placeholder=URL_EXAMPLE
                    prop:value=move || url.get()
                    on:input=move |ev| url.set(event_target_value(&ev))
                    style="flex:2;min-width:220px"
                />
                <input
                    type="text"
                    class="input"
                    aria-label="Model name"
                    list="paperbat-llm-models"
                    placeholder=move || if url.with(|u| u == CODEX_URL) { "Model (default)" } else { "Model" }
                    prop:value=move || model.get()
                    on:input=move |ev| model.set(event_target_value(&ev))
                    style="flex:1;min-width:150px"
                />
                <datalist id="paperbat-llm-models">
                    {move || models.get().into_iter().map(|m| view! { <option value=m></option> }).collect_view()}
                </datalist>
                <input
                    type="password"
                    class="input"
                    aria-label="API key"
                    hidden=move || url.with(|u| u == CODEX_URL)
                    autocomplete="off"
                    placeholder=move || if key_saved.get() { "Key tersimpan" } else { "API key" }
                    prop:value=move || api_key.get()
                    on:input=move |ev| api_key.set(event_target_value(&ev))
                    style="flex:1;min-width:150px"
                />
                <button type="button" class="btn btn-sm" disabled=move || busy.get() on:click=test_connection>
                    {move || i18n.t("chat.test", "Test connection")}
                </button>
            </div>
            </details>
            <Show when=move || url.with(|u| u != CODEX_URL) && (key_saved.get() || api_key.with(|k| !k.trim().is_empty()))>
                <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;margin-top:8px;font-size:12.5px;color:var(--text)">
                    <span aria-label="Status key">
                        {move || if key_saved.get() {
                            "✓ API key tersimpan di Windows Credential Manager untuk alamat ini."
                        } else {
                            "API key belum disimpan: hilang saat Paperbat ditutup."
                        }}
                    </span>
                    <Show when=move || api_key.with(|k| !k.trim().is_empty())>
                        <button type="button" class="btn btn-sm" on:click=save_key>"Simpan key"</button>
                    </Show>
                    <Show when=move || key_saved.get()>
                        <button type="button" class="btn btn-sm" on:click=forget_key>"Hapus key"</button>
                    </Show>
                </div>
            </Show>
            <Show when=has_sign_in>
                <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;margin-top:8px;font-size:12.5px;color:var(--text)">
                    <span aria-label="Status login">
                        {move || {
                            let name = if provider.get() == "codex" { "Codex (akun ChatGPT)" } else { "Claude" };
                            if provider.get() == "claude" && (key_saved.get() || api_key.with(|k| !k.trim().is_empty())) {
                                "Memakai API key, bukan login.".to_string()
                            } else {
                                match signed_in.get() {
                                    Some(true) => format!("✓ Sudah login ke {name}."),
                                    Some(false) => format!("Belum login ke {name}."),
                                    None => "Memeriksa login…".to_string(),
                                }
                            }
                        }}
                    </span>
                    <Show when=move || signed_in.get() == Some(false)>
                        <button type="button" class="btn btn-sm" disabled=move || busy.get() on:click=sign_in>
                            {move || if provider.get() == "codex" { "Login Codex" } else { "Login Claude" }}
                        </button>
                    </Show>
                    <Show when=move || signed_in.get() == Some(true) && !confirm_logout.get()>
                        <button type="button" class="btn btn-sm" disabled=move || busy.get() on:click=move |_| set_confirm_logout.set(true)>
                            "Logout"
                        </button>
                    </Show>
                    <Show when=move || confirm_logout.get()>
                        <span style="color:var(--crimson-text)">
                            {move || if provider.get() == "codex" {
                                "Codex di VS Code juga akan logout."
                            } else {
                                "Program ant di laptop ini juga akan logout."
                            }}
                        </span>
                        <button type="button" class="btn btn-sm" on:click=sign_out>"Ya, logout"</button>
                        <button type="button" class="btn btn-sm" on:click=move |_| set_confirm_logout.set(false)>"Batal"</button>
                    </Show>
                </div>
            </Show>
            <Show when=move || url.with(|u| !u.trim().is_empty() && !is_local(u))>
                <p role="note" style="margin-top:8px;font-size:12px;color:var(--text-muted)">
                    {move || {
                        let service = match provider.get() {
                            "claude" => "Claude (Anthropic)".to_string(),
                            "codex" => "OpenAI lewat Codex".to_string(),
                            "openai" => "OpenAI".to_string(),
                            _ => format!("server {}", url.get()),
                        };
                        format!("Teks dari dokumen Anda dikirim ke {service} untuk dijawab.")
                    }}
                </p>
            </Show>
            <Show when=move || !note.get().is_empty()>
                <p role="status" style="margin-top:8px;font-size:12px;color:var(--text-muted);white-space:pre-wrap;word-break:break-all">
                    {move || note.get()}
                </p>
            </Show>

            <div style="display:flex;flex-direction:column;gap:12px;margin:12px 0">
                {move || {
                    let current = conversation.get();
                    turns
                        .get()
                        .into_iter()
                        .filter(|t| t.conversation == current)
                        .map(|t| {
                            let (text, failed) = match t.answer {
                                Ok(a) => (a, false),
                                Err(e) => (e, true),
                            };
                            let copy_text = text.clone();
                            let sources = shown_sources(&text, t.sources);
                            view! {
                                <div class="space-hit-row">
                                    <strong style="color:var(--text)">{t.question}</strong>
                                    {if failed {
                                        view! {
                                            <div style="white-space:pre-wrap;overflow-wrap:anywhere;line-height:1.55;color:var(--crimson-text)">{text}</div>
                                        }.into_any()
                                    } else {
                                        view! { <Markdown text=text /> }.into_any()
                                    }}
                                    <button
                                        type="button"
                                        class="btn btn-sm"
                                        style="align-self:flex-start"
                                        on:click=move |_| {
                                            let done = copy_to_clipboard(&copy_text);
                                            set_note.set(if done { "Copied.".to_string() } else { "Copy failed.".to_string() });
                                        }
                                    >
                                        "Salin"
                                    </button>
                                    <div style="display:flex;flex-wrap:wrap;gap:6px">
                                    {sources
                                        .into_iter()
                                        .map(|s| {
                                            let path = s.path.clone();
                                            let page = s.page;
                                            view! {
                                                <button
                                                    type="button"
                                                    class="btn btn-sm"
                                                    style="align-self:flex-start"
                                                    title=s.excerpt
                                                    on:click=move |_| on_source.run((path.clone(), page))
                                                >
                                                    {format!("[{}] {} · page {}", s.number, s.file, s.page)}
                                                </button>
                                            }
                                        })
                                        .collect_view()}
                                    </div>
                                </div>
                            }
                        })
                        .collect_view()
                }}
            </div>

            <div role="group" aria-label="Skill penelitian" style="display:flex;gap:6px;flex-wrap:wrap;align-items:center;margin-bottom:8px">
                {move || {
                    let skills: &[(&str, &str)] = if paths.with(Vec::len) > 1 { &REVIEW_SKILLS } else { &FILE_SKILLS };
                    skills
                        .iter()
                        .map(|&(kind, label)| view! {
                            <button
                                type="button"
                                class="btn btn-sm"
                                disabled=move || busy.get() || paths.get().is_empty()
                                on:click=move |_| run_skill(kind, label)
                            >
                                {label}
                            </button>
                        })
                        .collect_view()
                }}
                <select
                    class="input"
                    aria-label="Bahasa hasil"
                    style="width:auto"
                    on:change=move |ev| set_language.set(event_target_value(&ev))
                >
                    <option value="Indonesian">"Bahasa Indonesia"</option>
                    <option value="English">"English"</option>
                </select>
            </div>

            <form on:submit=ask style="display:flex;gap:8px">
                <input
                    type="text"
                    class="input"
                    aria-label="Question"
                    placeholder=move || i18n.t("chat.placeholder", "Type a question, or a focus for the buttons above…")
                    prop:value=move || question.get()
                    on:input=move |ev| set_question.set(event_target_value(&ev))
                    style="flex:1"
                />
                <button
                    type="submit"
                    class="btn btn-primary"
                    disabled=move || busy.get() || paths.get().is_empty() || question.get().trim().is_empty()
                >
                    {move || i18n.t("chat.ask", "Ask")}
                </button>
            </form>
        </section>
    }
}
