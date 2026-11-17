"""Settings dialog module."""

from __future__ import annotations

import logging
from typing import Any, Protocol, cast

from PyQt6.QtWidgets import (
    QCheckBox,
    QComboBox,
    QDialog,
    QFormLayout,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QMessageBox,
    QPushButton,
    QSpinBox,
    QTabWidget,
    QVBoxLayout,
    QWidget,
)

logger = logging.getLogger(__name__)

FALLBACK_THEMES = {
    "dark": {
        "name": "Dark",
        "background": "#0f0f14",
        "surface": "#1a1a24",
        "surface_variant": "#252532",
        "primary": "#6366f1",
        "text": "#f1f5f9",
        "text_secondary": "#94a3b8",
        "border": "#334155",
    }
}


class _HotkeyParent(Protocol):
    _last_hotkey_error: str

    def register_hotkeys(self) -> bool: ...


class _ThemeParent(Protocol):
    def change_theme(self, theme_name: str) -> None: ...


def _hotkey_parent(value: object | None) -> _HotkeyParent | None:
    if value is not None and hasattr(value, "register_hotkeys"):
        return cast(_HotkeyParent, value)
    return None


def _theme_parent(value: object | None) -> _ThemeParent | None:
    if value is not None and hasattr(value, "change_theme"):
        return cast(_ThemeParent, value)
    return None


def _parse_bool_setting(value: object, default: bool = True) -> bool:
    if isinstance(value, bool):
        return value
    if value is None:
        return default
    normalized = str(value).strip().lower()
    if normalized in {"1", "true", "yes", "on"}:
        return True
    if normalized in {"0", "false", "no", "off"}:
        return False
    return default


def _parse_int_setting(value: object, default: int, minimum: int, maximum: int) -> int:
    try:
        parsed = int(str(value).strip())
    except (TypeError, ValueError, AttributeError):
        parsed = default
    return min(max(parsed, minimum), maximum)


class SettingsDialog(QDialog):
    def __init__(
        self, parent, db, current_theme, themes=None, max_history=100, logger_=None
    ):
        super().__init__(parent)
        self.db = db
        self.current_theme = current_theme
        self.themes = themes or FALLBACK_THEMES
        self.max_history = max_history
        self.logger = logger_ or logger
        self.setWindowTitle("⚙️ 설정")
        self.setMinimumSize(450, 400)
        self.apply_dialog_theme()
        self.init_ui()

    def apply_dialog_theme(self):
        theme = self.themes.get(self.current_theme, self.themes["dark"])
        self.setStyleSheet(
            f"""
            QDialog {{
                background-color: {theme["background"]};
                color: {theme["text"]};
            }}
            QGroupBox {{
                font-weight: bold;
                border: 1px solid {theme["border"]};
                border-radius: 8px;
                margin-top: 12px;
                padding-top: 10px;
            }}
            QGroupBox::title {{
                subcontrol-origin: margin;
                left: 12px;
                padding: 0 5px;
                color: {theme["primary"]};
            }}
            QComboBox, QSpinBox, QLineEdit {{
                background-color: {theme["surface_variant"]};
                border: 1px solid {theme["border"]};
                border-radius: 6px;
                padding: 6px;
                color: {theme["text"]};
            }}
            QLabel {{
                color: {theme["text"]};
            }}
            QPushButton {{
                background-color: {theme["surface_variant"]};
                border: none;
                border-radius: 6px;
                padding: 8px 16px;
                color: {theme["text"]};
            }}
            QPushButton:hover {{
                background-color: {theme["primary"]};
                color: white;
            }}
            QTabWidget::pane {{
                border: 1px solid {theme["border"]};
                border-radius: 6px;
                background-color: {theme["surface"]};
            }}
            QTabBar::tab {{
                background-color: {theme["surface_variant"]};
                color: {theme["text_secondary"]};
                padding: 8px 16px;
                border-top-left-radius: 6px;
                border-top-right-radius: 6px;
            }}
            QTabBar::tab:selected {{
                background-color: {theme["primary"]};
                color: white;
            }}
            """
        )

    def init_ui(self):
        layout = QVBoxLayout(self)
        tabs = QTabWidget()

        general_tab = QWidget()
        general_layout = QVBoxLayout(general_tab)

        theme_group = QGroupBox("🎨 테마")
        theme_layout = QFormLayout(theme_group)
        self.theme_combo = QComboBox()
        for key, theme in self.themes.items():
            self.theme_combo.addItem(theme["name"], key)
        theme_keys = list(self.themes.keys())
        if self.current_theme in theme_keys:
            current_theme_idx = theme_keys.index(self.current_theme)
        else:
            current_theme_idx = 0
            self.logger.warning(
                "Unknown theme setting '%s'; using '%s'",
                self.current_theme,
                theme_keys[0],
            )
        self.theme_combo.setCurrentIndex(current_theme_idx)
        theme_layout.addRow("테마 선택:", self.theme_combo)
        general_layout.addWidget(theme_group)

        history_group = QGroupBox("📋 히스토리")
        history_layout = QFormLayout(history_group)
        self.max_history_spin = QSpinBox()
        self.max_history_spin.setRange(10, 500)
        max_history_raw = self.db.get_setting("max_history", self.max_history)
        self.max_history_spin.setValue(
            _parse_int_setting(max_history_raw, int(self.max_history), 10, 500)
        )
        self.max_history_spin.setToolTip(
            "값을 줄이면 제한을 초과한 고정되지 않은 오래된 항목이 영구 삭제됩니다."
        )
        history_layout.addRow("최대 저장 개수:", self.max_history_spin)
        self.max_history_warning = QLabel(
            "값을 줄이면 제한을 초과한 고정되지 않은 오래된 항목이 영구 삭제됩니다."
        )
        self.max_history_warning.setWordWrap(True)
        history_layout.addRow("", self.max_history_warning)
        general_layout.addWidget(history_group)

        mini_window_group = QGroupBox("🔲 미니 창")
        mini_window_layout = QFormLayout(mini_window_group)
        self.mini_window_enabled = QCheckBox("미니 클립보드 창 활성화")
        mini_enabled_raw = self.db.get_setting("mini_window_enabled", "true")
        self.mini_window_enabled.setChecked(
            _parse_bool_setting(mini_enabled_raw, default=True)
        )
        self.mini_window_enabled.setToolTip(
            "비활성화하면 Alt+V 단축키로 미니 창이 열리지 않습니다."
        )
        mini_window_layout.addRow(self.mini_window_enabled)
        general_layout.addWidget(mini_window_group)

        logging_group = QGroupBox("📝 로깅")
        logging_layout = QFormLayout(logging_group)
        self.log_level_combo = QComboBox()
        log_levels = [
            ("DEBUG - 상세 디버깅", "DEBUG"),
            ("INFO - 일반 정보", "INFO"),
            ("WARNING - 경고만", "WARNING"),
            ("ERROR - 오류만", "ERROR"),
        ]
        for name, value in log_levels:
            self.log_level_combo.addItem(name, value)
        current_level = str(self.db.get_setting("log_level", "INFO") or "INFO").upper()
        level_values = [v for _, v in log_levels]
        if current_level in level_values:
            self.log_level_combo.setCurrentIndex(level_values.index(current_level))
        else:
            self.log_level_combo.setCurrentIndex(level_values.index("INFO"))
        logging_layout.addRow("로깅 레벨:", self.log_level_combo)
        general_layout.addWidget(logging_group)

        general_layout.addStretch()
        tabs.addTab(general_tab, "일반")

        shortcut_tab = QWidget()
        shortcut_layout = QVBoxLayout(shortcut_tab)
        shortcut_info = QLabel(
            """
<b>키보드 단축키</b><br><br>
<b>Ctrl+Shift+V</b> - 창 표시/숨기기<br>
<b>Ctrl+C</b> - 선택 항목 복사<br>
<b>Delete</b> - 선택 항목 삭제<br>
<b>Ctrl+P</b> - 고정/해제 토글<br>
<b>Enter</b> - 붙여넣기<br>
<b>Escape</b> - 창 숨기기<br>
<b>Ctrl+F</b> - 검색창 포커스<br>
<b>Alt+A</b> - 선택 항목 작업 실행<br>
<b>↑/↓</b> - 리스트 탐색
        """
        )
        shortcut_info.setWordWrap(True)
        shortcut_layout.addWidget(shortcut_info)
        shortcut_layout.addStretch()
        tabs.addTab(shortcut_tab, "단축키")
        layout.addWidget(tabs)

        btn_layout = QHBoxLayout()
        btn_save = QPushButton("저장")
        btn_save.clicked.connect(self.save_settings)
        btn_cancel = QPushButton("취소")
        btn_cancel.clicked.connect(self.reject)
        btn_layout.addStretch()
        btn_layout.addWidget(btn_save)
        btn_layout.addWidget(btn_cancel)
        layout.addLayout(btn_layout)

    @staticmethod
    def _setting_value_matches(expected: object, actual: object) -> bool:
        return str(actual) == str(expected)

    def _save_and_verify_setting(self, key: str, value: object) -> bool:
        ok = self.db.set_setting(key, value)
        if ok is False:
            self.logger.warning("Setting write failed: %s", key)
            return False
        read_back = self.db.get_setting(key, None)
        if not self._setting_value_matches(value, read_back):
            self.logger.warning(
                "Setting read-back mismatch for %s: expected=%r actual=%r",
                key,
                value,
                read_back,
            )
            return False
        return True

    def _show_setting_save_error(self, key: str) -> None:
        QMessageBox.critical(
            self,
            "설정 저장 실패",
            f"'{key}' 설정을 저장하지 못했습니다.\n설정을 닫지 않고 유지합니다.",
        )

    def save_settings(self):
        selected_theme = cast(str, self.theme_combo.currentData() or self.current_theme)
        current_theme = self.current_theme
        previous_max_history = _parse_int_setting(
            self.db.get_setting("max_history", self.max_history),
            int(self.max_history),
            10,
            500,
        )
        previous_mini_enabled = str(
            self.db.get_setting("mini_window_enabled", "true") or "true"
        )
        new_max_history = self.max_history_spin.value()

        if not self._save_and_verify_setting("theme", selected_theme):
            self._show_setting_save_error("theme")
            return
        if not self._save_and_verify_setting("max_history", new_max_history):
            self._show_setting_save_error("max_history")
            return

        selected_log_level = cast(str, self.log_level_combo.currentData() or "INFO")
        if not self._save_and_verify_setting("log_level", selected_log_level):
            self._show_setting_save_error("log_level")
            return
        log_level_map = {
            "DEBUG": logging.DEBUG,
            "INFO": logging.INFO,
            "WARNING": logging.WARNING,
            "ERROR": logging.ERROR,
        }
        if selected_log_level in log_level_map:
            level = log_level_map[selected_log_level]
            root_logger = logging.getLogger()
            root_logger.setLevel(level)
            for handler in root_logger.handlers:
                handler.setLevel(level)
            self.logger.setLevel(level)
            for handler in self.logger.handlers:
                handler.setLevel(level)

        mini_enabled = "true" if self.mini_window_enabled.isChecked() else "false"
        hotkey_parent = _hotkey_parent(self.parent())
        hotkey_warning = ""
        if mini_enabled != previous_mini_enabled:
            if not self._save_and_verify_setting("mini_window_enabled", mini_enabled):
                self._show_setting_save_error("mini_window_enabled")
                return
            if hotkey_parent is not None and hotkey_parent.register_hotkeys() is False:
                if not self._save_and_verify_setting(
                    "mini_window_enabled", previous_mini_enabled
                ):
                    self._show_setting_save_error("mini_window_enabled")
                    return
                hotkey_parent.register_hotkeys()
                self.mini_window_enabled.setChecked(
                    _parse_bool_setting(previous_mini_enabled, default=True)
                )
                hotkey_error = (
                    getattr(hotkey_parent, "_last_hotkey_error", "")
                    or "unknown hotkey registration error"
                )
                hotkey_warning = (
                    "설정 저장은 완료됐지만 미니 창 핫키 재적용에 실패해 해당 설정만 되돌렸습니다.\n\n"
                    f"오류: {hotkey_error}"
                )
        else:
            if not self._save_and_verify_setting("mini_window_enabled", mini_enabled):
                self._show_setting_save_error("mini_window_enabled")
                return

        if new_max_history < previous_max_history and hasattr(self.db, "cleanup"):
            try:
                self.db.cleanup()
                parent = cast(Any, self.parent())
                if parent is not None and hasattr(parent, "load_data"):
                    parent.load_data()
                if parent is not None and hasattr(parent, "update_status_bar"):
                    parent.update_status_bar()
            except Exception as cleanup_exc:
                self.logger.warning(
                    "Immediate cleanup after max_history change failed: %s", cleanup_exc
                )

        if selected_theme != current_theme:
            theme_parent = _theme_parent(self.parent())
            if theme_parent is not None:
                theme_parent.change_theme(selected_theme)
            if not hotkey_warning:
                QMessageBox.information(
                    self, "테마 변경", "설정한 테마가 적용되었습니다."
                )

        if hotkey_warning:
            QMessageBox.warning(self, "일부 설정 되돌림", hotkey_warning)

        self.accept()

    def get_selected_theme(self):
        return self.theme_combo.currentData()


__all__ = ["SettingsDialog", "FALLBACK_THEMES"]
