//! Item and menu actions (Single Responsibility: what clicks do).
//!
//! Copies, deletes, title fetches, transforms, collections, import/export,
//! history clearing and the update flow. Every DB write goes through
//! `jobs::edit`/`jobs::run` off the UI thread.

use super::*;

impl MainView {
    pub(super) fn copy(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        jobs::edit(
            &self.state,
            &self.events,
            window,
            cx,
            move |state| paste::copy_item(state, &state.write_guard, id),
            |_, result, window, cx| {
                let message = match result {
                    Ok(()) => "복사했습니다.",
                    Err(e) => {
                        tracing::error!("Copy failed: {:?}", e);
                        "복사하지 못했습니다. 다시 시도해 주세요."
                    }
                };
                toast(message, window, cx);
            },
        );
    }

    pub(super) fn copy_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected {
            self.copy(id, window, cx);
        }
    }

    pub(super) fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(self.selected) else {
            return;
        };
        let id = self.items[index].id;
        let next = self
            .items
            .get(index + 1)
            .or(index.checked_sub(1).and_then(|i| self.items.get(i)))
            .map(|item| item.id);
        self.deleting = Some((id, next));
        jobs::edit(
            &self.state,
            &self.events,
            window,
            cx,
            move |state| state.db.soft_delete(id),
            |_, result, window, cx| {
                let message = match result {
                    Ok(()) => "휴지통으로 옮겼습니다.",
                    Err(e) => {
                        tracing::error!("Delete failed: {:?}", e);
                        "삭제하지 못했습니다."
                    }
                };
                toast(message, window, cx);
            },
        );
    }

    pub(super) fn fetch_title(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let events = self.events.clone();
        jobs::run(
            &self.state,
            window,
            cx,
            move |state| services::fetch_title(state, &events, id),
            |_, result, window, cx| {
                let message = match result {
                    Ok(true) => "페이지 제목을 가져오는 중입니다.",
                    Ok(false) => "이 항목에는 주소가 없습니다.",
                    Err(e) => {
                        tracing::error!("Title fetch failed: {:?}", e);
                        "페이지 제목을 가져오지 못했습니다."
                    }
                };
                toast(message, window, cx);
            },
        );
    }

    pub(super) fn open_transform(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.selected_item().filter(|item| can_transform(item)) else {
            return;
        };
        transform::open(&self.state, item, &self.events, window, cx);
    }

    // ---------- Menu actions ----------

    pub(super) fn send(&self, command: Command) {
        let _ = self.commands.try_send(command);
    }

    pub(super) fn add_collection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("예: 업무"));
        name.update(cx, |name, cx| name.focus(window, cx));
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (this, input) = (this.clone(), name.clone());
            dialog
                .confirm()
                .title("새 컬렉션")
                .child(Input::new(&name))
                .ok_text("만들기")
                .cancel_text("취소")
                .on_ok(move |_, window, cx| {
                    let name = input.read(cx).value().trim().to_string();
                    if name.is_empty() {
                        return false;
                    }
                    let _ = this.update(cx, |this, cx| {
                        this.change(
                            "컬렉션을 만들지 못했습니다.",
                            move |state| {
                                state.db.add_collection(&name, "📁", "#6366f1").map(|_| ())
                            },
                            window,
                            cx,
                        );
                    });
                    true
                })
        });
    }

    pub(super) fn delete_collection(
        &mut self,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(collection) = self.collections.iter().find(|c| c.id == id) else {
            return;
        };
        let this = cx.weak_entity();
        confirm(
            format!("컬렉션 “{}” 삭제", collection.name),
            "안에 있던 항목은 기록에 그대로 남습니다.",
            "삭제",
            true,
            move |window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.filters.collection == Some(id) {
                        this.filters.collection = None;
                    }
                    this.change(
                        "컬렉션을 삭제하지 못했습니다.",
                        move |state| state.db.delete_collection(id),
                        window,
                        cx,
                    );
                });
            },
            window,
            cx,
        );
    }

    pub(super) fn export(&mut self, kind: ExportKind, window: &mut Window, cx: &mut Context<Self>) {
        let target = cx.prompt_for_new_path(&documents_dir(), Some(kind.file_name()));
        let state = self.state.clone();
        let saver = Saver::get(cx);
        cx.spawn_in(window, async move |_, cx| {
            let path = match target.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(e)) => {
                    tracing::error!("Save dialog failed: {:?}", e);
                    return;
                }
            };
            let result = cx
                .background_executor()
                .spawn(async move {
                    let _ = saver.flush(&state.db);
                    let text = match kind {
                        ExportKind::Json => import_export::export_to_json(&state.db),
                        ExportKind::Csv => import_export::export_to_csv(&state.db),
                        ExportKind::Markdown => import_export::export_to_markdown(&state.db),
                    }?;
                    std::fs::write(&path, text)?;
                    smartclipboard_core::errors::Result::Ok(path)
                })
                .await;
            let message = match result {
                Ok(path) => format!("내보냈습니다: {}", path.display()),
                Err(e) => {
                    tracing::error!("Export failed: {:?}", e);
                    format!("내보내지 못했습니다. {e}")
                }
            };
            let _ = cx.update(|window, cx| toast(message, window, cx));
        })
        .detach();
    }

    pub(super) fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let source = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("JSON 또는 CSV 파일 선택".into()),
        });
        let state = self.state.clone();
        let events = self.events.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = source.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move {
                    let count = import_file(&state, path)?;
                    // The window may be closed and open again by now.
                    events(AppEvent::history_edited());
                    smartclipboard_core::errors::Result::Ok(count)
                })
                .await;
            let _ = this.update_in(cx, |_, window, cx| {
                let message = match result {
                    Ok(summary) => {
                        let mut text = format!(
                            "기록 {}개, 스니펫 {}개를 가져왔습니다.",
                            summary.history, summary.snippets
                        );
                        if summary.skipped > 0 {
                            text.push_str(&format!(" {}개는 건너뛰었습니다.", summary.skipped));
                        }
                        text
                    }
                    Err(e) => {
                        tracing::error!("Import failed: {:?}", e);
                        format!("가져오지 못했습니다. {e}")
                    }
                };
                toast(message, window, cx);
            });
        })
        .detach();
    }

    pub(super) fn clear_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        confirm(
            "전체 기록 삭제",
            "고정한 항목을 제외한 모든 기록을 휴지통으로 옮깁니다.",
            "휴지통으로 이동",
            true,
            move |window, cx| {
                let _ = this.update(cx, |this, cx| {
                    jobs::edit(
                        &this.state,
                        &this.events,
                        window,
                        cx,
                        move |state| state.db.soft_delete_all(),
                        |_, result, window, cx| match result {
                            Ok(moved) => {
                                toast(format!("{moved}개를 휴지통으로 옮겼습니다."), window, cx)
                            }
                            Err(e) => {
                                tracing::error!("Clear history failed: {:?}", e);
                                toast("기록을 삭제하지 못했습니다.", window, cx);
                            }
                        },
                    );
                });
            },
            window,
            cx,
        );
    }

    pub(super) fn check_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        toast("업데이트를 확인하는 중입니다.", window, cx);
        jobs::run(
            &self.state,
            window,
            cx,
            |_| updates::check(),
            |this, result, window, cx| {
                this.update_busy = false;
                match result {
                    Ok(update) => match update.version {
                        Some(version) if update.status == "available" => {
                            let this = cx.weak_entity();
                            confirm(
                                format!("새 버전 v{version}"),
                                format!(
                                    "지금 버전은 v{}입니다. 내려받을까요?",
                                    update.current_version
                                ),
                                "내려받기",
                                false,
                                move |window, cx| {
                                    let _ = this
                                        .update(cx, |this, cx| this.download_update(window, cx));
                                },
                                window,
                                cx,
                            );
                        }
                        _ => toast(
                            format!("최신 버전입니다. (v{})", update.current_version),
                            window,
                            cx,
                        ),
                    },
                    Err(e) => {
                        tracing::error!("Update check failed: {:?}", e);
                        toast("업데이트를 확인하지 못했습니다.", window, cx);
                    }
                }
            },
        );
    }

    pub(super) fn download_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.update_busy = true;
        toast("업데이트를 내려받는 중입니다.", window, cx);
        jobs::run(
            &self.state,
            window,
            cx,
            |_| updates::download(),
            |this, result, window, cx| {
                this.update_busy = false;
                match result {
                    Ok(download) => {
                        let view = cx.weak_entity();
                        confirm(
                            format!("v{} 설치 준비 완료", download.version),
                            "파일 검증을 마쳤습니다. 설치하고 다시 시작할까요?",
                            "설치",
                            false,
                            move |window, cx| {
                                let path = download.staged_path.clone();
                                let _ =
                                    view.update(cx, |this, cx| this.apply_update(path, window, cx));
                            },
                            window,
                            cx,
                        );
                    }
                    Err(e) => {
                        tracing::error!("Update download failed: {:?}", e);
                        toast("업데이트를 내려받지 못했습니다.", window, cx);
                    }
                }
            },
        );
    }

    pub(super) fn open_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        jobs::run(
            &self.state,
            window,
            cx,
            |state| state.db.vault_has_password(),
            |this, result, window, cx| match result {
                Ok(has_password) => vault::open(&this.state, has_password, window, cx),
                Err(e) => {
                    tracing::error!("Vault check failed: {:?}", e);
                    toast("보관함을 열지 못했습니다.", window, cx);
                }
            },
        );
    }

    /// Checks the update once more, starts the installer and quits.
    pub(super) fn apply_update(
        &mut self,
        staged_path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        toast("업데이트를 설치하는 중입니다.", window, cx);
        let commands = self.commands.clone();
        jobs::run(
            &self.state,
            window,
            cx,
            move |_| {
                updates::apply(&staged_path)?;
                // Sent from here: the installer now waits for this process to
                // exit, even if the window was closed in the meantime.
                let _ = commands.try_send(Command::Quit);
                Ok(())
            },
            |this, result, window, cx| {
                this.update_busy = false;
                if let Err(e) = result {
                    tracing::error!("Update failed: {:?}", e);
                    toast("업데이트를 설치하지 못했습니다.", window, cx);
                }
            },
        );
    }
}

#[derive(Clone, Copy)]
pub(super) enum ExportKind {
    Json,
    Csv,
    Markdown,
}

impl ExportKind {
    pub(super) const ALL: [Self; 3] = [Self::Json, Self::Csv, Self::Markdown];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Json => "JSON (다시 가져오기용)",
            Self::Csv => "CSV",
            Self::Markdown => "Markdown",
        }
    }

    pub(super) fn file_name(self) -> &'static str {
        match self {
            Self::Json => "smartclipboard.json",
            Self::Csv => "smartclipboard.csv",
            Self::Markdown => "smartclipboard.md",
        }
    }
}

pub(super) fn documents_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_default();
    let documents = home.join("Documents");
    if documents.is_dir() {
        documents
    } else {
        home
    }
}

#[derive(Debug)]
pub(super) struct ImportSummary {
    pub(super) history: usize,
    pub(super) snippets: usize,
    pub(super) skipped: usize,
}

pub(super) fn import_file(
    state: &AppState,
    path: PathBuf,
) -> smartclipboard_core::errors::Result<ImportSummary> {
    // Reject an oversized file before reading it: the core length check
    // would only fire after the whole file is already in memory.
    let len = std::fs::metadata(&path)
        .map(|m| m.len() as usize)
        .unwrap_or(usize::MAX);
    import_export::check_import_size(len)?;
    let text = std::fs::read_to_string(&path)?;
    let text = text.trim_start_matches('\u{feff}');
    let is_csv = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("csv"));
    let (history, snippets, skipped) = if is_csv {
        import_export::import_from_csv(text, &state.db)
    } else {
        import_export::import_from_json(text, &state.db)
    }?;
    Ok(ImportSummary {
        history,
        snippets,
        skipped,
    })
}

#[cfg(test)]
mod import_file_tests {
    use super::*;

    #[test]
    fn oversized_import_file_is_rejected_before_reading() {
        let probe_dir =
            std::env::temp_dir().join(format!("sc-import-probe-{}", std::process::id()));
        std::fs::create_dir_all(&probe_dir).expect("probe dir");
        let path = probe_dir.join("huge.json");
        let big = vec![b'x'; import_export::MAX_IMPORT_BYTES + 1];
        std::fs::write(&path, &big).expect("probe file");
        drop(big);
        let state = AppState::new(
            smartclipboard_core::database::Database::open_read_write(probe_dir.join("probe.db"))
                .expect("probe db"),
        );
        let err = import_file(&state, path).expect_err("oversized file must be rejected");
        assert!(
            err.to_string().contains("too large"),
            "unexpected error: {err}"
        );
        std::fs::remove_dir_all(&probe_dir).ok();
    }
}
