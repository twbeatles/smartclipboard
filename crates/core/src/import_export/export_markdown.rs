//! Markdown export (Single Responsibility: human-readable document writer).

use crate::database::file_paths::file_paths_from_content;
use crate::database::Database;
use crate::errors::Result;

use super::limits::{check_export_size, export_size_estimate};

/// Export history to a Markdown document (Python markdown_codec layout).
pub fn export_to_markdown(db: &Database) -> Result<String> {
    // Markdown skips image binaries, so blobs are excluded from the bound.
    check_export_size(export_size_estimate(db, false)?)?;
    let items = db.list_history_all()?;
    let mut out = String::new();
    out.push_str("# SmartClipboard Pro 히스토리\n\n");
    out.push_str(&format!(
        "내보낸 날짜: {}\n\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
    ));
    out.push_str("---\n\n");

    for item in items {
        let pin_mark = if item.pinned { "[PIN] " } else { "" };
        let icon = match item.r#type.as_str() {
            "LINK" => "[L]",
            "IMAGE" => "[I]",
            "CODE" => "[C]",
            "COLOR" => "[K]",
            "FILE" => "[F]",
            _ => "[T]",
        };
        out.push_str(&format!("### {}{} {}\n\n", pin_mark, icon, item.timestamp));
        match item.r#type.as_str() {
            "IMAGE" => {
                let label = if item.content.is_empty() {
                    "[이미지 항목]".to_string()
                } else {
                    item.content.clone()
                };
                out.push_str(&format!(
                    "{}\n\n> 이미지 바이너리 데이터는 Markdown 내보내기에서 제외됩니다.\n\n",
                    label
                ));
            }
            "FILE" => {
                let paths = file_paths_from_content(&item.content);
                let lines = if paths.is_empty() {
                    vec![if item.content.is_empty() {
                        "[파일 항목]".to_string()
                    } else {
                        item.content.clone()
                    }]
                } else {
                    paths
                };
                out.push_str("```text\n");
                out.push_str(&lines.join("\n"));
                out.push_str("\n```\n\n");
            }
            "CODE" => {
                out.push_str(&format!("```\n{}\n```\n\n", item.content));
            }
            "LINK" => {
                out.push_str(&format!("[{0}]({0})\n\n", item.content));
            }
            _ => {
                out.push_str(&format!("{}\n\n", item.content));
            }
        }
        out.push_str("---\n\n");
    }
    check_export_size(out.len() as u64)?;
    Ok(out)
}
