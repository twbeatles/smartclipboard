import base64
import csv
import datetime
import json
import os
import sqlite3
import tempfile
import unittest
from pathlib import Path
from typing import Any, cast
from unittest import mock

from PyQt6.QtWidgets import QApplication
from smartclipboard_app.features.import_export.backup import (
    inspect_restore_database,
    replace_database_from_backup,
    validate_restore_database,
)
from smartclipboard_app.managers.export_import import ExportImportManager
from smartclipboard_app.managers.secure_vault import HAS_CRYPTO, SecureVaultManager
from smartclipboard_core.actions import (
    HAS_WEB,
    ClipboardActionManager,
    extract_first_url,
)
from smartclipboard_core.app_paths import get_app_directory as get_core_app_directory
from smartclipboard_core.database import ClipboardDB
from smartclipboard_core.db_parts.search.schema import _execute_add_column
from smartclipboard_core.file_paths import (
    build_file_paths_detail_text,
    build_file_paths_tooltip,
    describe_file_paths_with_status,
    file_content_from_paths,
    file_signature_from_paths,
)
from smartclipboard_core.limits import IMAGE_CLIPBOARD_MAX_BYTES

TEST_TMP_ROOT = os.path.join(os.getcwd(), ".tmp-unittest")
os.makedirs(TEST_TMP_ROOT, exist_ok=True)


def _workspace_tempdir():
    return tempfile.TemporaryDirectory(dir=TEST_TMP_ROOT)


class FakeActionDB:
    def __init__(self, actions):
        self._actions = actions
        self.updated_titles = []
        self.contents = {}

    def get_clipboard_actions(self):
        return self._actions

    def update_url_title(self, item_id, title):
        self.updated_titles.append((item_id, title))
        return True

    def get_content(self, item_id):
        return self.contents.get(item_id)


class _FakeHTMLResponse:
    def __init__(
        self,
        body,
        content_type="text/html; charset=utf-8",
        status_code=200,
        headers=None,
    ):
        self._body = body.encode("utf-8") if isinstance(body, str) else body
        self.headers = {"Content-Type": content_type}
        if headers:
            self.headers.update(headers)
        self.status_code = status_code
        self.encoding = "utf-8"
        self.closed = False

    def raise_for_status(self):
        if self.status_code >= 400:
            raise RuntimeError(f"HTTP {self.status_code}")

    def iter_content(self, chunk_size=65536):
        for start in range(0, len(self._body), chunk_size):
            yield self._body[start : start + chunk_size]

    def close(self):
        self.closed = True


class CoreActionTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.app = QApplication.instance() or QApplication([])

    def test_extract_first_url(self):
        text = "prefix https://example.com/path?q=1 suffix"
        self.assertEqual(extract_first_url(text), "https://example.com/path?q=1")

    def test_extract_first_url_trims_trailing_punctuation(self):
        text = "참고 링크: https://example.com/path?q=1, 다음 문장."
        self.assertEqual(extract_first_url(text), "https://example.com/path?q=1")

    def test_fetch_title_uses_extracted_url(self):
        db = FakeActionDB([(1, "fetch", r"https?://", "fetch_title", "{}", 1, 0)])
        manager = ClipboardActionManager(db)
        captured = {}

        def fake_fetch(url, item_id, action_name):
            captured["url"] = url
            captured["item_id"] = item_id
            captured["action_name"] = action_name

        manager.fetch_url_title_async = fake_fetch
        results = manager.process("링크: https://example.com/a?b=1 내용", item_id=7)

        self.assertEqual(results, [])
        self.assertEqual(captured["url"], "https://example.com/a?b=1")
        self.assertEqual(captured["item_id"], 7)

    def test_fetch_title_without_url_returns_notify(self):
        db = FakeActionDB([(1, "fetch", r".*", "fetch_title", "{}", 1, 0)])
        manager = ClipboardActionManager(db)
        results = manager.process("url 없음", item_id=11)

        self.assertEqual(len(results), 1)
        self.assertEqual(results[0][1]["type"], "notify")
        self.assertIn("URL", results[0][1]["message"])

    def test_process_chains_replace_text_results_for_later_actions(self):
        db = FakeActionDB(
            [
                (1, "lower", r"^FOO$", "transform", '{"mode":"lower"}', 1, 2),
                (2, "notify", r"^foo$", "notify", '{"message":"lowered"}', 1, 1),
            ]
        )
        manager = ClipboardActionManager(db)

        results = manager.process("FOO", item_id=15)

        self.assertEqual(len(results), 2)
        self.assertEqual(results[0][1]["type"], "replace_text")
        self.assertEqual(results[0][1]["text"], "foo")
        self.assertEqual(results[1][1]["type"], "notify")
        self.assertEqual(results[1][1]["message"], "lowered")

    def test_handle_title_result_ignores_updates_after_shutdown(self):
        db = FakeActionDB([(1, "fetch", r".*", "fetch_title", "{}", 1, 0)])
        manager = ClipboardActionManager(db)
        emitted = []
        manager.action_completed.connect(
            lambda action_name, result: emitted.append((action_name, result))
        )

        manager.shutdown(wait_timeout_ms=1)
        manager._handle_title_result({"title": "Example", "item_id": 9}, "fetch")

        self.assertEqual(db.updated_titles, [])
        self.assertEqual(emitted, [])

    @unittest.skipUnless(HAS_WEB, "web libraries not installed")
    def test_fetch_title_logic_blocks_private_urls_before_request(self):
        with mock.patch("smartclipboard_core.actions.requests.get") as get_mock:
            result = ClipboardActionManager._fetch_title_logic(
                "http://127.0.0.1/admin", 5
            )

        get_mock.assert_not_called()
        self.assertEqual(result["title"], None)
        self.assertIn("blocked", result.get("error", ""))

    @unittest.skipUnless(HAS_WEB, "web libraries not installed")
    def test_fetch_title_logic_returns_html_title_for_safe_url(self):
        response = _FakeHTMLResponse(
            "<html><head><title>Example Title</title></head><body></body></html>"
        )
        with (
            mock.patch(
                "smartclipboard_core.actions.socket.getaddrinfo",
                return_value=[(0, 0, 0, "", ("93.184.216.34", 443))],
            ),
            mock.patch(
                "smartclipboard_core.actions.requests.get", return_value=response
            ),
        ):
            result = ClipboardActionManager._fetch_title_logic(
                "https://example.com/path", 8
            )

        self.assertEqual(result["title"], "Example Title")
        self.assertEqual(result["item_id"], 8)
        self.assertTrue(response.closed)

    @unittest.skipUnless(HAS_WEB, "web libraries not installed")
    def test_fetch_title_logic_blocks_private_hostname_after_dns_resolution(self):
        with (
            mock.patch(
                "smartclipboard_core.actions.socket.getaddrinfo",
                return_value=[(0, 0, 0, "", ("10.0.0.8", 80))],
            ),
            mock.patch("smartclipboard_core.actions.requests.get") as get_mock,
        ):
            result = ClipboardActionManager._fetch_title_logic(
                "http://internal.example/path", 6
            )

        get_mock.assert_not_called()
        self.assertEqual(result["title"], None)
        self.assertIn("blocked", result.get("error", ""))

    @unittest.skipUnless(HAS_WEB, "web libraries not installed")
    def test_fetch_title_logic_blocks_redirect_to_private_target(self):
        redirect_response = _FakeHTMLResponse(
            "",
            status_code=302,
            headers={"Location": "http://10.0.0.5/admin"},
        )
        with (
            mock.patch(
                "smartclipboard_core.actions.socket.getaddrinfo",
                return_value=[(0, 0, 0, "", ("93.184.216.34", 80))],
            ),
            mock.patch(
                "smartclipboard_core.actions.requests.get",
                return_value=redirect_response,
            ) as get_mock,
        ):
            result = ClipboardActionManager._fetch_title_logic(
                "http://example.com/start", 10
            )

        self.assertEqual(get_mock.call_count, 1)
        self.assertEqual(result["title"], None)
        self.assertIn("blocked", result.get("error", ""))

    def test_format_phone_supports_expanded_korean_patterns(self):
        manager = ClipboardActionManager(FakeActionDB([]))
        cases = {
            "021234567": "02-123-4567",
            "0212345678": "02-1234-5678",
            "0312345678": "031-234-5678",
            "01012345678": "010-1234-5678",
            "05051234567": "0505-123-4567",
            "15881234": "1588-1234",
        }

        for raw, expected in cases.items():
            with self.subTest(raw=raw):
                result = manager.format_phone(raw)
                self.assertIsNotNone(result)
                result = cast(dict[str, Any], result)
                self.assertEqual(result["formatted"], expected)

    def test_fetch_url_title_async_deduplicates_inflight_requests_by_url(self):
        db = FakeActionDB([])
        manager = ClipboardActionManager(db)
        started_workers = []
        manager.threadpool.start = cast(
            Any, lambda worker: started_workers.append(worker)
        )

        manager.fetch_url_title_async("https://example.com/post", 1, "fetch")
        manager.fetch_url_title_async("https://example.com/post", 2, "fetch")

        self.assertEqual(len(started_workers), 1)
        self.assertEqual(manager._pending_by_url["https://example.com/post"], {1, 2})
        self.assertEqual(manager.threadpool.maxThreadCount(), 4)

    def test_fetch_url_title_async_uses_in_memory_cache(self):
        db = FakeActionDB([])
        db.contents[3] = ("Cached https://example.com/cache", None, "LINK")
        manager = ClipboardActionManager(db)
        manager._title_cache["https://example.com/cache"] = "Cached Title"

        start_calls = []
        manager.threadpool.start = cast(Any, lambda worker: start_calls.append(worker))
        emitted = []
        manager.action_completed.connect(
            lambda action_name, result: emitted.append((action_name, result))
        )

        manager.fetch_url_title_async("https://example.com/cache", 3, "fetch")

        self.assertEqual(start_calls, [])
        self.assertEqual(db.updated_titles, [(3, "Cached Title")])
        self.assertEqual(emitted[0][1]["title"], "Cached Title")

    def test_title_cache_expires_and_evicts_lru_entries(self):
        manager = ClipboardActionManager(FakeActionDB([]))
        now = {"value": 1000.0}
        manager._time_func = lambda: now["value"]
        manager._title_cache_ttl_seconds = 10
        manager._title_cache_max_entries = 2

        manager._set_cached_title("https://example.com/a", "A")
        manager._set_cached_title("https://example.com/b", "B")
        self.assertEqual(manager._get_cached_title("https://example.com/a"), "A")
        manager._set_cached_title("https://example.com/c", "C")

        self.assertNotIn("https://example.com/b", manager._title_cache)
        now["value"] = 1011.0
        self.assertIsNone(manager._get_cached_title("https://example.com/a"))
        self.assertNotIn("https://example.com/a", manager._title_cache)

    def test_handle_title_result_updates_all_subscribers_for_same_url(self):
        db = FakeActionDB([])
        db.contents[1] = ("first https://example.com/shared", None, "LINK")
        db.contents[2] = ("second https://example.com/shared", None, "LINK")
        manager = ClipboardActionManager(db)
        manager._pending_by_url["https://example.com/shared"] = {1, 2}
        manager._pending_action_name_by_url["https://example.com/shared"] = "fetch"

        manager._handle_title_result(
            {"url": "https://example.com/shared", "title": "Shared Title"},
            "https://example.com/shared",
        )

        self.assertEqual(db.updated_titles, [(1, "Shared Title"), (2, "Shared Title")])
        self.assertEqual(
            manager._title_cache["https://example.com/shared"], "Shared Title"
        )

    def test_handle_title_result_ignores_stale_item_url(self):
        db = FakeActionDB([])
        db.contents[5] = ("moved to https://example.com/other", None, "LINK")
        manager = ClipboardActionManager(db)
        manager._pending_by_url["https://example.com/original"] = {5}
        manager._pending_action_name_by_url["https://example.com/original"] = "fetch"

        manager._handle_title_result(
            {"url": "https://example.com/original", "title": "Late Title"},
            "https://example.com/original",
        )

        self.assertEqual(db.updated_titles, [])


class CoreDatabaseTests(unittest.TestCase):
    def setUp(self):
        self.tmpdir = _workspace_tempdir()
        self.db_path = os.path.join(self.tmpdir.name, "clipboard_history_v6.db")
        self.db = ClipboardDB(db_file=self.db_path, app_dir=self.tmpdir.name)

    def tearDown(self):
        self.db.close()
        self.tmpdir.cleanup()

    def test_add_snippet_success(self):
        self.assertTrue(self.db.add_snippet("greeting", "hello world"))
        snippets = self.db.get_snippets()
        self.assertEqual(len(snippets), 1)
        self.assertEqual(snippets[0][1], "greeting")
        self.assertEqual(snippets[0][2], "hello world")

    def test_cleanup_respects_max_history_and_keeps_pinned(self):
        self.db.set_setting("max_history", 10)

        pinned_ids = []
        for i in range(2):
            item_id = self.db.add_item(f"pinned-{i}", None, "TEXT")
            pinned_ids.append(item_id)
            self.db.toggle_pin(item_id)

        for i in range(30):
            self.db.add_item(f"normal-{i}", None, "TEXT")

        self.db.cleanup()

        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute("SELECT COUNT(*) FROM history WHERE pinned = 0")
            unpinned_count = cursor.fetchone()[0]
            cursor.execute("SELECT COUNT(*) FROM history WHERE pinned = 1")
            pinned_count = cursor.fetchone()[0]

        self.assertLessEqual(unpinned_count, 10)
        self.assertEqual(pinned_count, 2)

    def test_cleanup_returns_deleted_history_row_count(self):
        kept_id = None
        for i in range(3):
            kept_id = self.db.add_item(f"cleanup-count-{i}", None, "TEXT")

        deleted_count = self.db.cleanup(max_history=1)

        self.assertEqual(deleted_count, 2)
        rows = self.db.get_items("", "전체")
        self.assertEqual([row[0] for row in rows], [kept_id])

    def test_backup_db_creates_target_file(self):
        target_file = os.path.join(self.tmpdir.name, "manual_backup.db")
        ok = self.db.backup_db(target_path=target_file, force=True)

        self.assertTrue(ok)
        self.assertTrue(os.path.exists(target_file))

    def test_restore_database_validation_separates_full_and_minimal_profiles(self):
        minimal_path = os.path.join(self.tmpdir.name, "minimal-restore.db")
        conn = sqlite3.connect(minimal_path)
        try:
            conn.execute(
                "CREATE TABLE history (id INTEGER PRIMARY KEY, content TEXT, image_data BLOB, type TEXT, timestamp TEXT)"
            )
            conn.execute("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT)")
            conn.commit()
        finally:
            conn.close()

        self.assertEqual(inspect_restore_database(minimal_path)[2], "minimal")
        self.assertEqual(
            validate_restore_database(minimal_path, mode="minimal"), (True, None)
        )
        full_valid, full_error = validate_restore_database(minimal_path, mode="full")
        self.assertFalse(full_valid)
        self.assertIn("missing required table", str(full_error))

        full_path = os.path.join(self.tmpdir.name, "full-restore.db")
        full_db = ClipboardDB(db_file=full_path, app_dir=self.tmpdir.name)
        full_db.close()
        self.assertEqual(inspect_restore_database(full_path)[2], "full")
        self.assertEqual(
            validate_restore_database(full_path, mode="full"), (True, None)
        )

    def test_replace_database_from_backup_removes_target_wal_sidecars(self):
        source_path = os.path.join(self.tmpdir.name, "source.db")
        target_path = os.path.join(self.tmpdir.name, "target.db")
        for path, value in ((source_path, "source"), (target_path, "target")):
            conn = sqlite3.connect(path)
            try:
                conn.execute("CREATE TABLE marker (value TEXT)")
                conn.execute("INSERT INTO marker (value) VALUES (?)", (value,))
                conn.commit()
            finally:
                conn.close()

        for suffix in ("-wal", "-shm"):
            with open(f"{target_path}{suffix}", "wb") as fh:
                fh.write(b"stale")

        replace_database_from_backup(source_path, target_path)

        self.assertFalse(os.path.exists(f"{target_path}-wal"))
        self.assertFalse(os.path.exists(f"{target_path}-shm"))
        conn = sqlite3.connect(target_path)
        try:
            value = conn.execute("SELECT value FROM marker").fetchone()[0]
        finally:
            conn.close()
        self.assertEqual(value, "source")

    def test_missing_row_updates_return_false(self):
        self.assertFalse(self.db.set_item_metadata(999999, use_count=1))
        self.assertFalse(self.db.set_item_tags(999999, "tag"))
        self.assertFalse(self.db.update_url_title(999999, "title"))
        self.assertFalse(self.db.update_snippet(999999, "name", "content"))
        self.assertFalse(self.db.delete_snippet(999999))

    def test_unique_indexes_merge_collection_duplicates_and_clear_duplicate_shortcuts(
        self,
    ):
        self.db.close()
        if os.path.exists(self.db_path):
            os.remove(self.db_path)
        conn = sqlite3.connect(self.db_path)
        try:
            cursor = conn.cursor()
            cursor.execute(
                "CREATE TABLE collections (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, icon TEXT, color TEXT, created_at TEXT)"
            )
            cursor.execute(
                "CREATE TABLE snippets (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, content TEXT NOT NULL, shortcut TEXT, category TEXT, created_at TEXT)"
            )
            cursor.execute(
                "CREATE TABLE history (id INTEGER PRIMARY KEY AUTOINCREMENT, content TEXT, image_data BLOB, type TEXT, timestamp TEXT, collection_id INTEGER)"
            )
            cursor.execute("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT)")
            cursor.execute(
                "INSERT INTO collections (id, name, icon, color, created_at) VALUES (1, 'Work', '', '', '')"
            )
            cursor.execute(
                "INSERT INTO collections (id, name, icon, color, created_at) VALUES (2, ' Work ', '', '', '')"
            )
            cursor.execute(
                "INSERT INTO history (id, content, image_data, type, timestamp, collection_id) VALUES (1, 'item', NULL, 'TEXT', '2026-04-01 00:00:00', 2)"
            )
            cursor.execute(
                "INSERT INTO snippets (id, name, content, shortcut, category, created_at) VALUES (1, 'first', 'a', 'sc', '일반', '')"
            )
            cursor.execute(
                "INSERT INTO snippets (id, name, content, shortcut, category, created_at) VALUES (2, 'second', 'b', 'sc', '일반', '')"
            )
            conn.commit()
        finally:
            conn.close()

        self.db = ClipboardDB(db_file=self.db_path, app_dir=self.tmpdir.name)

        collections = self.db.get_collections()
        self.assertEqual([(row[0], row[1]) for row in collections], [(1, "Work")])
        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute("SELECT collection_id FROM history WHERE id = 1")
            self.assertEqual(cursor.fetchone()[0], 1)
            cursor.execute("SELECT id, shortcut FROM snippets ORDER BY id")
            self.assertEqual(cursor.fetchall(), [(1, "sc"), (2, "")])

    def test_update_pin_orders_success(self):
        ids = []
        for i in range(3):
            item_id = self.db.add_item(f"pin-order-{i}", None, "TEXT")
            self.db.toggle_pin(item_id)
            ids.append(item_id)

        expected_order = [ids[2], ids[0], ids[1]]
        self.assertTrue(self.db.update_pin_orders(expected_order))

        pinned_items = self.db.get_items("", "📌 고정")
        self.assertEqual([row[0] for row in pinned_items], expected_order)

    def test_update_pin_orders_rollback_on_invalid_item(self):
        pinned_ids = []
        for i in range(2):
            item_id = self.db.add_item(f"rollback-pin-{i}", None, "TEXT")
            self.db.toggle_pin(item_id)
            pinned_ids.append(item_id)

        invalid_unpinned_id = self.db.add_item("rollback-normal", None, "TEXT")

        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute(
                "SELECT id, pin_order FROM history WHERE id IN (?, ?) ORDER BY id",
                (pinned_ids[0], pinned_ids[1]),
            )
            before = dict(cursor.fetchall())

        ok = self.db.update_pin_orders(
            [pinned_ids[1], invalid_unpinned_id, pinned_ids[0]]
        )
        self.assertFalse(ok)

        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute(
                "SELECT id, pin_order FROM history WHERE id IN (?, ?) ORDER BY id",
                (pinned_ids[0], pinned_ids[1]),
            )
            after = dict(cursor.fetchall())
        self.assertEqual(before, after)

    def test_get_items_by_tag_exact_match(self):
        only_a_id = self.db.add_item("tag-only-a", None, "TEXT")
        only_data_id = self.db.add_item("tag-only-data", None, "TEXT")
        both_id = self.db.add_item("tag-both", None, "TEXT")

        self.db.set_item_tags(only_a_id, "a")
        self.db.set_item_tags(only_data_id, "data")
        self.db.set_item_tags(both_id, "a, data")

        a_ids = {row[0] for row in self.db.get_items_by_tag("a")}
        data_ids = {row[0] for row in self.db.get_items_by_tag("data")}
        at_ids = {row[0] for row in self.db.get_items_by_tag("at")}

        self.assertEqual(a_ids, {only_a_id, both_id})
        self.assertEqual(data_ids, {only_data_id, both_id})
        self.assertEqual(at_ids, set())

    def test_get_items_keeps_pinned_first_with_custom_pin_order(self):
        normal_first = self.db.add_item("normal-first", None, "TEXT")
        pinned_a = self.db.add_item("pinned-a", None, "TEXT")
        pinned_b = self.db.add_item("pinned-b", None, "TEXT")
        pinned_c = self.db.add_item("pinned-c", None, "TEXT")
        normal_last = self.db.add_item("normal-last", None, "TEXT")

        self.db.toggle_pin(pinned_a)
        self.db.toggle_pin(pinned_b)
        self.db.toggle_pin(pinned_c)

        expected_pinned_order = [pinned_c, pinned_a, pinned_b]
        self.assertTrue(self.db.update_pin_orders(expected_pinned_order))

        items = self.db.get_items("", "전체")
        self.assertEqual([row[0] for row in items[:3]], expected_pinned_order)
        self.assertTrue(all(row[4] == 1 for row in items[:3]))
        self.assertTrue(all(row[4] == 0 for row in items[3:]))
        self.assertIn(normal_first, [row[0] for row in items[3:]])
        self.assertIn(normal_last, [row[0] for row in items[3:]])

    def test_soft_delete_restore_preserves_metadata(self):
        item_id = self.db.add_item("meta-item", None, "TEXT")
        self.db.set_item_tags(item_id, "alpha, beta")
        self.db.set_note(item_id, "important note")
        self.db.update_url_title(item_id, "Important URL title")
        self.db.toggle_bookmark(item_id)
        collection_id = self.db.add_collection("work")
        self.assertTrue(collection_id)
        self.assertTrue(self.db.assign_to_collection(item_id, collection_id))
        self.db.toggle_pin(item_id)
        self.db.increment_use_count(item_id)
        self.db.increment_use_count(item_id)

        self.assertTrue(self.db.soft_delete(item_id))
        deleted_rows = self.db.get_deleted_items()
        self.assertEqual(len(deleted_rows), 1)
        deleted_id = deleted_rows[0][0]

        self.assertTrue(self.db.restore_item(deleted_id))

        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute(
                "SELECT tags, note, bookmark, collection_id, pinned, pin_order, use_count, url_title "
                "FROM history WHERE content = ?",
                ("meta-item",),
            )
            restored = cursor.fetchone()

        self.assertIsNotNone(restored)
        self.assertEqual(restored[0], "alpha, beta")
        self.assertEqual(restored[1], "important note")
        self.assertEqual(restored[2], 1)
        self.assertEqual(restored[3], collection_id)
        self.assertEqual(restored[4], 1)
        self.assertGreaterEqual(restored[5], 0)
        self.assertEqual(restored[6], 2)
        self.assertEqual(restored[7], "Important URL title")

    def test_restore_item_clears_deleted_collection_reference(self):
        collection_id = self.db.add_collection("restore-target")
        self.assertTrue(collection_id)

        item_id = self.db.add_item("orphan-collection-item", None, "TEXT")
        self.assertTrue(self.db.assign_to_collection(item_id, collection_id))
        self.assertTrue(self.db.soft_delete(item_id))

        deleted_id = self.db.get_deleted_items()[0][0]
        self.assertTrue(self.db.delete_collection(collection_id))
        self.assertTrue(self.db.restore_item(deleted_id))

        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute(
                "SELECT collection_id FROM history WHERE content = ?",
                ("orphan-collection-item",),
            )
            row = cursor.fetchone()

        self.assertIsNotNone(row)
        self.assertIsNone(row[0])
        uncategorized_contents = {row[1] for row in self.db.get_items_uncategorized()}
        self.assertIn("orphan-collection-item", uncategorized_contents)

    def test_restore_item_merges_duplicate_text_without_creating_new_row(self):
        deleted_item_id = self.db.add_item("same-text", None, "TEXT")
        self.db.set_item_tags(deleted_item_id, "alpha")
        self.db.set_note(deleted_item_id, "from trash")
        self.db.update_url_title(deleted_item_id, "deleted title")
        self.db.toggle_bookmark(deleted_item_id)
        self.db.increment_use_count(deleted_item_id)
        self.db.increment_use_count(deleted_item_id)
        self.assertTrue(self.db.soft_delete(deleted_item_id))

        active_item_id = self.db.add_item("same-text", None, "TEXT")
        self.db.set_item_tags(active_item_id, "beta")
        self.db.toggle_pin(active_item_id)
        self.db.increment_use_count(active_item_id)

        deleted_id = self.db.get_deleted_items()[0][0]
        self.assertTrue(self.db.restore_item(deleted_id))

        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute(
                "SELECT id, tags, note, bookmark, pinned, use_count, url_title FROM history WHERE content = ?",
                ("same-text",),
            )
            rows = cursor.fetchall()

        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0][0], active_item_id)
        self.assertEqual(rows[0][1], "beta, alpha")
        self.assertEqual(rows[0][2], "from trash")
        self.assertEqual(rows[0][3], 1)
        self.assertEqual(rows[0][4], 1)
        self.assertEqual(rows[0][5], 3)
        self.assertEqual(rows[0][6], "deleted title")

    def test_restore_item_merges_duplicate_file_without_creating_new_row(self):
        file_content = file_content_from_paths(
            [os.path.join(self.tmpdir.name, "a.txt")]
        )
        deleted_item_id = self.db.add_item(file_content, None, "FILE")
        self.db.set_item_tags(deleted_item_id, "archive")
        self.db.increment_use_count(deleted_item_id)
        self.assertTrue(self.db.soft_delete(deleted_item_id))

        active_item_id = self.db.add_item(file_content, None, "FILE")
        self.db.set_note(active_item_id, "active note")
        self.db.increment_use_count(active_item_id)

        deleted_id = self.db.get_deleted_items()[0][0]
        self.assertTrue(self.db.restore_item(deleted_id))

        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute(
                "SELECT id, tags, note, use_count FROM history WHERE type = 'FILE' AND content = ?",
                (file_content,),
            )
            rows = cursor.fetchall()

        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0][0], active_item_id)
        self.assertEqual(rows[0][1], "archive")
        self.assertEqual(rows[0][2], "active note")
        self.assertEqual(rows[0][3], 2)

    def test_cleanup_vacuum_uses_separate_counter(self):
        calls = {"vacuum": 0}

        def tracer(sql):
            if "VACUUM" in sql.upper():
                calls["vacuum"] += 1

        self.db.conn.set_trace_callback(tracer)
        try:
            for _ in range(50):
                self.db.cleanup(max_history=50)
        finally:
            self.db.conn.set_trace_callback(None)

        self.assertGreaterEqual(calls["vacuum"], 1)
        self.assertEqual(self.db.cleanup_count, 0)

    def test_duplicate_rule_helpers(self):
        self.assertFalse(self.db.is_duplicate_copy_rule(r"\s+", "trim", ""))
        self.assertTrue(self.db.add_copy_rule("trim-rule", r"\s+", "trim"))
        self.assertTrue(self.db.is_duplicate_copy_rule(r"\s+", "trim", ""))

        self.assertFalse(
            self.db.is_duplicate_clipboard_action(r"https?://", "fetch_title", "{}")
        )
        self.assertTrue(
            self.db.add_clipboard_action("fetch", r"https?://", "fetch_title", "{}")
        )
        self.assertTrue(
            self.db.is_duplicate_clipboard_action(r"https?://", "fetch_title", "{}")
        )

    def test_move_items_to_collection_bulk(self):
        item_a = self.db.add_item("bulk-a", None, "TEXT")
        item_b = self.db.add_item("bulk-b", None, "TEXT")
        item_c = self.db.add_item("bulk-c", None, "TEXT")
        collection_id = self.db.add_collection("bulk")
        self.assertTrue(collection_id)

        moved = self.db.move_items_to_collection(
            [item_a, item_b, item_b, item_c], collection_id
        )
        self.assertEqual(moved, 3)

        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute(
                "SELECT COUNT(*) FROM history WHERE id IN (?, ?, ?) AND collection_id = ?",
                (item_a, item_b, item_c, collection_id),
            )
            assigned = cursor.fetchone()[0]
        self.assertEqual(assigned, 3)

    def test_delete_collection_returns_false_for_missing_target(self):
        self.assertFalse(self.db.delete_collection(999999))

    def test_assign_to_collection_returns_false_for_missing_item(self):
        collection_id = self.db.add_collection("assign-target")
        self.assertTrue(collection_id)
        self.assertFalse(self.db.assign_to_collection(999999, collection_id))

    def test_duplicate_text_updates_existing_row_and_preserves_metadata(self):
        item_id = self.db.add_item("duplicate-text", None, "TEXT")
        other_id = self.db.add_item("other-text", None, "TEXT")
        collection_id = self.db.add_collection("duplicates")
        self.assertTrue(collection_id)

        self.db.set_item_tags(item_id, "alpha")
        self.db.set_note(item_id, "keep this note")
        self.db.toggle_bookmark(item_id)
        self.assertTrue(self.db.assign_to_collection(item_id, collection_id))
        self.db.increment_use_count(item_id)
        self.db.increment_use_count(item_id)
        self.assertTrue(
            self.db.set_item_metadata(item_id, timestamp="2000-01-01 00:00:00")
        )
        self.assertTrue(
            self.db.set_item_metadata(other_id, timestamp="2000-01-02 00:00:00")
        )

        updated_id = self.db.add_item("duplicate-text", None, "LINK")

        self.assertEqual(updated_id, item_id)
        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute(
                "SELECT type, tags, note, bookmark, collection_id, use_count FROM history WHERE id = ?",
                (item_id,),
            )
            row = cursor.fetchone()
        self.assertEqual(row, ("LINK", "alpha", "keep this note", 1, collection_id, 2))

        items = self.db.get_items("", "전체")
        self.assertEqual(items[0][0], item_id)
        self.assertEqual(items[1][0], other_id)

    def test_duplicate_file_updates_existing_row_and_preserves_metadata(self):
        file_a = os.path.join(self.tmpdir.name, "alpha.txt")
        file_b = os.path.join(self.tmpdir.name, "beta.txt")
        with open(file_a, "w", encoding="utf-8") as fh:
            fh.write("alpha")
        with open(file_b, "w", encoding="utf-8") as fh:
            fh.write("beta")

        first_id = self.db.add_item(
            file_content_from_paths([file_a, file_b]), None, "FILE"
        )
        self.assertTrue(first_id)
        self.db.set_item_tags(first_id, "files")
        self.db.set_note(first_id, "keep file metadata")
        self.db.toggle_bookmark(first_id)
        self.db.increment_use_count(first_id)

        updated_id = self.db.add_item(
            file_content_from_paths([file_b, file_a]), None, "FILE"
        )

        self.assertEqual(updated_id, first_id)
        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute(
                "SELECT content, tags, note, bookmark, use_count, file_path FROM history WHERE id = ?",
                (first_id,),
            )
            row = cursor.fetchone()

        self.assertEqual(row[0], file_content_from_paths([file_b, file_a]))
        self.assertEqual(row[1], "files")
        self.assertEqual(row[2], "keep file metadata")
        self.assertEqual(row[3], 1)
        self.assertEqual(row[4], 1)
        self.assertEqual(row[5], os.path.abspath(file_b))

    def test_export_import_json_round_trip_preserves_image_item(self):
        image_bytes = b"fake-image-payload"
        item_id = self.db.add_item("[이미지 캡처]", image_bytes, "IMAGE")
        self.assertTrue(item_id)

        export_manager = ExportImportManager(self.db)
        export_path = os.path.join(self.tmpdir.name, "clipboard_export.json")
        exported = export_manager.export_json(export_path, include_metadata=True)

        self.assertEqual(exported, 1)
        with open(export_path, "r", encoding="utf-8") as fh:
            payload = json.load(fh)
        self.assertEqual(payload["items"][0]["type"], "IMAGE")
        self.assertIn("image_data_b64", payload["items"][0])

        dst_tmp = _workspace_tempdir()
        dst_db = None
        try:
            dst_db = ClipboardDB(
                db_file=os.path.join(dst_tmp.name, "clipboard_history_v6.db"),
                app_dir=dst_tmp.name,
            )
            imported = ExportImportManager(dst_db).import_json(export_path)
            self.assertEqual(imported, 1)

            items = dst_db.get_items("", "전체")
            self.assertEqual(len(items), 1)
            restored = dst_db.get_content(items[0][0])
            if restored is None:
                self.fail(
                    "Imported image item could not be loaded from the destination DB"
                )
            content, blob, ptype = restored
            self.assertEqual(content, "[이미지 캡처]")
            self.assertEqual(blob, image_bytes)
            self.assertEqual(ptype, "IMAGE")
        finally:
            if dst_db is not None:
                dst_db.close()
            dst_tmp.cleanup()

    def test_import_json_skips_oversized_image_item(self):
        import_path = os.path.join(self.tmpdir.name, "oversized-image.json")
        image_bytes = b"x" * (IMAGE_CLIPBOARD_MAX_BYTES + 1)
        payload = {
            "items": [
                {
                    "content": "[이미지 캡처]",
                    "type": "IMAGE",
                    "timestamp": "2026-04-10 10:00:00",
                    "image_data_b64": base64.b64encode(image_bytes).decode("ascii"),
                }
            ]
        }
        with open(import_path, "w", encoding="utf-8") as fh:
            json.dump(payload, fh, ensure_ascii=False)

        manager = ExportImportManager(self.db)
        imported = manager.import_json(import_path)

        self.assertEqual(imported, 0)
        self.assertTrue(manager.last_import_report["success"])
        self.assertEqual(manager.last_import_report["skipped"], 1)
        self.assertIn(
            "이미지 항목이 너무 커서", "\n".join(manager.last_import_report["warnings"])
        )
        self.assertEqual(self.db.get_items("", "전체"), [])

    def test_json_migration_round_trip_preserves_url_title(self):
        item_id = self.db.add_item("https://example.com/title", None, "LINK")
        self.assertTrue(item_id)
        self.db.update_url_title(item_id, "Example Page Title")

        export_path = os.path.join(self.tmpdir.name, "url-title-export.json")
        exported = ExportImportManager(self.db).export_json(
            export_path, include_metadata=True
        )
        self.assertEqual(exported, 1)

        with open(export_path, "r", encoding="utf-8") as fh:
            payload = json.load(fh)
        self.assertTrue(payload["migration_mode"])
        self.assertEqual(payload["items"][0]["url_title"], "Example Page Title")

        dst_tmp = _workspace_tempdir()
        dst_db = None
        try:
            dst_db = ClipboardDB(
                db_file=os.path.join(dst_tmp.name, "clipboard_history_v6.db"),
                app_dir=dst_tmp.name,
            )
            self.assertEqual(ExportImportManager(dst_db).import_json(export_path), 1)
            with dst_db.lock:
                cursor = dst_db.conn.cursor()
                cursor.execute(
                    "SELECT url_title FROM history WHERE content = ?",
                    ("https://example.com/title",),
                )
                row = cursor.fetchone()
            self.assertEqual(row[0], "Example Page Title")
        finally:
            if dst_db is not None:
                dst_db.close()
            dst_tmp.cleanup()

    def test_export_import_file_round_trip_preserves_paths_in_json_and_csv(self):
        file_a = os.path.join(self.tmpdir.name, "file-a.txt")
        folder_b = os.path.join(self.tmpdir.name, "folder-b")
        with open(file_a, "w", encoding="utf-8") as fh:
            fh.write("file-a")
        os.makedirs(folder_b, exist_ok=True)

        content = file_content_from_paths([file_a, folder_b])
        item_id = self.db.add_item(content, None, "FILE")
        self.assertTrue(item_id)

        manager = ExportImportManager(self.db)
        json_path = os.path.join(self.tmpdir.name, "files.json")
        csv_path = os.path.join(self.tmpdir.name, "files.csv")
        self.assertEqual(manager.export_json(json_path), 1)
        self.assertEqual(manager.export_csv(csv_path), 1)

        with open(json_path, "r", encoding="utf-8") as fh:
            payload = json.load(fh)
        self.assertEqual(payload["items"][0]["type"], "FILE")
        self.assertEqual(
            payload["items"][0]["file_paths"],
            [os.path.abspath(file_a), os.path.abspath(folder_b)],
        )

        dst_tmp = _workspace_tempdir()
        dst_db = None
        csv_db = None
        try:
            dst_db = ClipboardDB(
                db_file=os.path.join(dst_tmp.name, "clipboard_history_v6.db"),
                app_dir=dst_tmp.name,
            )
            imported_json = ExportImportManager(dst_db).import_json(json_path)
            self.assertEqual(imported_json, 1)
            restored_json = dst_db.get_content(dst_db.get_items("", "전체")[0][0])
            self.assertEqual(restored_json, (content, None, "FILE"))

            csv_db = ClipboardDB(
                db_file=os.path.join(dst_tmp.name, "clipboard_history_csv.db"),
                app_dir=dst_tmp.name,
            )
            imported_csv = ExportImportManager(csv_db).import_csv(csv_path)
            self.assertEqual(imported_csv, 1)
            restored_csv = csv_db.get_content(csv_db.get_items("", "전체")[0][0])
            self.assertEqual(restored_csv, (content, None, "FILE"))
        finally:
            if dst_db is not None:
                dst_db.close()
            if csv_db is not None:
                csv_db.close()
            dst_tmp.cleanup()

    def test_import_json_file_paths_rejects_relative_paths_but_keeps_absolute_and_file_urls(
        self,
    ):
        file_a = os.path.join(self.tmpdir.name, "import-a.txt")
        file_b = os.path.join(self.tmpdir.name, "import-b.txt")
        with open(file_a, "w", encoding="utf-8") as fh:
            fh.write("a")
        with open(file_b, "w", encoding="utf-8") as fh:
            fh.write("b")

        import_path = os.path.join(self.tmpdir.name, "strict-files.json")
        payload = {
            "items": [
                {
                    "content": "[파일 항목]",
                    "type": "FILE",
                    "file_paths": ["relative.txt", file_a, Path(file_b).as_uri()],
                    "timestamp": "2026-04-10 10:00:00",
                }
            ]
        }
        with open(import_path, "w", encoding="utf-8") as fh:
            json.dump(payload, fh, ensure_ascii=False)

        manager = ExportImportManager(self.db)
        imported = manager.import_json(import_path)

        self.assertEqual(imported, 1)
        self.assertIn("상대 경로", "\n".join(manager.last_import_report["warnings"]))
        restored = self.db.get_content(self.db.get_items("", "전체")[0][0])
        self.assertEqual(
            restored, (file_content_from_paths([file_a, file_b]), None, "FILE")
        )

    def test_import_csv_file_paths_rejects_relative_paths_but_keeps_absolute_and_file_urls(
        self,
    ):
        file_a = os.path.join(self.tmpdir.name, "csv-import-a.txt")
        file_b = os.path.join(self.tmpdir.name, "csv-import-b.txt")
        with open(file_a, "w", encoding="utf-8") as fh:
            fh.write("a")
        with open(file_b, "w", encoding="utf-8") as fh:
            fh.write("b")

        import_path = os.path.join(self.tmpdir.name, "strict-files.csv")
        with open(import_path, "w", encoding="utf-8-sig", newline="") as fh:
            writer = csv.writer(fh)
            writer.writerow(["내용", "유형", "시간", "고정", "사용횟수"])
            writer.writerow(
                [
                    f"relative.txt\n{file_a}\n{Path(file_b).as_uri()}",
                    "FILE",
                    "2026-04-10 10:00:00",
                    "아니오",
                    "0",
                ]
            )

        manager = ExportImportManager(self.db)
        imported = manager.import_csv(import_path)

        self.assertEqual(imported, 1)
        self.assertIn("상대 경로", "\n".join(manager.last_import_report["warnings"]))
        restored = self.db.get_content(self.db.get_items("", "전체")[0][0])
        self.assertEqual(
            restored, (file_content_from_paths([file_a, file_b]), None, "FILE")
        )

    def test_export_and_import_reports_capture_summary_details(self):
        item_id = self.db.add_item("report-item", None, "TEXT")
        self.assertTrue(item_id)
        manager = ExportImportManager(self.db)
        export_path = os.path.join(self.tmpdir.name, "report.json")

        exported = manager.export_json(export_path, include_metadata=True)
        self.assertEqual(exported, 1)
        self.assertTrue(manager.last_export_report["success"])
        self.assertEqual(manager.last_export_report["format"], "json")
        self.assertEqual(manager.last_export_report["exported"], 1)

        dst_tmp = _workspace_tempdir()
        dst_db = None
        try:
            dst_db = ClipboardDB(
                db_file=os.path.join(dst_tmp.name, "clipboard_history_v6.db"),
                app_dir=dst_tmp.name,
            )
            dst_manager = ExportImportManager(dst_db)
            imported = dst_manager.import_json(export_path)
            self.assertEqual(imported, 1)
            self.assertTrue(dst_manager.last_import_report["success"])
            self.assertEqual(dst_manager.last_import_report["format"], "json")
            self.assertIsNotNone(dst_manager.last_import_report["backup_path"])
            self.assertTrue(
                os.path.exists(dst_manager.last_import_report["backup_path"])
            )
        finally:
            if dst_db is not None:
                dst_db.close()
            dst_tmp.cleanup()

    def test_import_json_rejects_non_list_items(self):
        import_path = os.path.join(self.tmpdir.name, "bad-items.json")
        with open(import_path, "w", encoding="utf-8") as fh:
            json.dump({"items": {"bad": True}}, fh)

        manager = ExportImportManager(self.db)
        imported = manager.import_json(import_path)

        self.assertEqual(imported, -1)
        self.assertIn("items list", manager.last_import_report["error"])

    def test_import_json_normalizes_metadata_values(self):
        import_path = os.path.join(self.tmpdir.name, "metadata.json")
        payload = {
            "items": [
                {
                    "content": "metadata-item",
                    "type": "TEXT",
                    "timestamp": "2026-04-10 10:00:00",
                    "pinned": "yes",
                    "bookmark": "no",
                    "pin_order": "-2",
                    "use_count": "7",
                    "tags": ["alpha"],
                    "note": 123,
                    "collection_id": "bad",
                }
            ]
        }
        with open(import_path, "w", encoding="utf-8") as fh:
            json.dump(payload, fh, ensure_ascii=False)

        manager = ExportImportManager(self.db)
        self.assertEqual(manager.import_json(import_path), 1)

        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute(
                "SELECT pinned, bookmark, pin_order, use_count, tags, note, collection_id FROM history WHERE content = ?",
                ("metadata-item",),
            )
            row = cursor.fetchone()
        self.assertEqual(row, (1, 0, 0, 7, "['alpha']", "123", None))
        self.assertTrue(manager.last_import_report["warnings"])

    def test_import_json_rolls_back_all_rows_on_unexpected_failure(self):
        payload = {
            "items": [
                {
                    "content": "first-item",
                    "type": "TEXT",
                    "timestamp": "2026-04-10 10:00:00",
                },
                {
                    "content": "second-item",
                    "type": "TEXT",
                    "timestamp": "2026-04-10 10:01:00",
                },
            ]
        }
        import_path = os.path.join(self.tmpdir.name, "rollback.json")
        with open(import_path, "w", encoding="utf-8") as fh:
            json.dump(payload, fh, ensure_ascii=False)

        manager = ExportImportManager(self.db)
        original_add_item_locked = self.db._add_item_locked
        call_count = {"value": 0}

        def failing_add_item_locked(
            cursor, content, image_data, type_tag, timestamp=None
        ):
            call_count["value"] += 1
            if call_count["value"] == 2:
                raise RuntimeError("simulated import failure")
            return original_add_item_locked(
                cursor, content, image_data, type_tag, timestamp=timestamp
            )

        with mock.patch.object(
            self.db, "_add_item_locked", side_effect=failing_add_item_locked
        ):
            imported = manager.import_json(import_path)

        self.assertEqual(imported, -1)
        self.assertEqual(self.db.get_items("", "?꾩껜"), [])
        self.assertIsNotNone(manager.last_import_report["backup_path"])
        self.assertTrue(os.path.exists(manager.last_import_report["backup_path"]))

    def test_file_signature_backfill_restores_missing_values(self):
        file_a = os.path.join(self.tmpdir.name, "sig-a.txt")
        file_b = os.path.join(self.tmpdir.name, "sig-b.txt")
        with open(file_a, "w", encoding="utf-8") as fh:
            fh.write("alpha")
        with open(file_b, "w", encoding="utf-8") as fh:
            fh.write("beta")

        item_id = self.db.add_item(
            file_content_from_paths([file_a, file_b]), None, "FILE"
        )
        expected_signature = file_signature_from_paths([file_a, file_b])
        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute(
                "UPDATE history SET file_signature = '' WHERE id = ?", (item_id,)
            )
            self.db.conn.commit()

        self.db.create_tables()

        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute(
                "SELECT file_signature FROM history WHERE id = ?", (item_id,)
            )
            restored_signature = cursor.fetchone()[0]
        self.assertEqual(restored_signature, expected_signature)

    def test_cleanup_uses_timestamp_order_for_refreshed_duplicates(self):
        first_id = self.db.add_item("duplicate-cleanup", None, "TEXT")
        second_id = self.db.add_item("keep-or-delete", None, "TEXT")
        self.assertTrue(
            self.db.set_item_metadata(first_id, timestamp="2000-01-01 00:00:00")
        )
        self.assertTrue(
            self.db.set_item_metadata(second_id, timestamp="2000-01-02 00:00:00")
        )

        refreshed_id = self.db.add_item("duplicate-cleanup", None, "TEXT")
        self.assertEqual(refreshed_id, first_id)

        self.db.cleanup(max_history=1)

        remaining = self.db.get_items("", "전체")
        self.assertEqual([row[0] for row in remaining], [first_id])

    def test_soft_delete_unpinned_moves_items_to_trash_with_metadata(self):
        pinned_id = self.db.add_item("pinned-keep", None, "TEXT")
        trash_id = self.db.add_item("trash-target", None, "TEXT")
        self.db.toggle_pin(pinned_id)
        self.db.set_item_tags(trash_id, "alpha")
        self.db.set_note(trash_id, "keep meta")
        self.db.update_url_title(trash_id, "bulk title")
        self.db.toggle_bookmark(trash_id)
        self.db.increment_use_count(trash_id)

        moved = self.db.soft_delete_unpinned()
        self.assertEqual(moved, 1)

        items = self.db.get_items("", "전체")
        self.assertEqual([row[0] for row in items], [pinned_id])

        deleted_rows = self.db.get_deleted_items()
        self.assertEqual(len(deleted_rows), 1)
        deleted_id = deleted_rows[0][0]
        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute(
                "SELECT original_id, tags, note, bookmark, pinned, use_count, url_title "
                "FROM deleted_history WHERE id = ?",
                (deleted_id,),
            )
            row = cursor.fetchone()
        self.assertEqual(row, (trash_id, "alpha", "keep meta", 1, 0, 1, "bulk title"))

    def test_import_json_reuses_existing_collection_names_across_reimports(self):
        source_collection_id = self.db.add_collection("work", "📁", "#123456")
        self.assertTrue(source_collection_id)
        item_id = self.db.add_item("collection-item", None, "TEXT")
        self.assertTrue(item_id)
        self.db.set_item_metadata(item_id, collection_id=source_collection_id)

        export_path = os.path.join(self.tmpdir.name, "collections-export.json")
        exported = ExportImportManager(self.db).export_json(
            export_path, include_metadata=True
        )
        self.assertEqual(exported, 1)

        dst_tmp = _workspace_tempdir()
        dst_db = None
        try:
            dst_db = ClipboardDB(
                db_file=os.path.join(dst_tmp.name, "clipboard_history_v6.db"),
                app_dir=dst_tmp.name,
            )
            dst_manager = ExportImportManager(dst_db)
            existing_id = dst_db.add_collection(" work ", "📂", "#abcdef")
            self.assertTrue(existing_id)

            self.assertEqual(dst_manager.import_json(export_path), 1)
            self.assertEqual(dst_manager.import_json(export_path), 1)

            collections = dst_db.get_collections()
            self.assertEqual(len(collections), 1)
            self.assertEqual(collections[0][0], existing_id)

            with dst_db.lock:
                cursor = dst_db.conn.cursor()
                cursor.execute(
                    "SELECT DISTINCT collection_id FROM history WHERE content = ?",
                    ("collection-item",),
                )
                mapped_ids = {row[0] for row in cursor.fetchall()}
            self.assertEqual(mapped_ids, {existing_id})
        finally:
            if dst_db is not None:
                dst_db.close()
            dst_tmp.cleanup()

    def test_export_filters_match_across_formats_and_keep_image_binary_only_in_json(
        self,
    ):
        old_image_id = self.db.add_item("[이미지 캡처]", b"old-image", "IMAGE")
        new_image_id = self.db.add_item("[이미지 캡처]", b"new-image", "IMAGE")
        text_id = self.db.add_item("visible-text", None, "TEXT")

        self.assertTrue(
            self.db.set_item_metadata(old_image_id, timestamp="2026-03-20 09:00:00")
        )
        self.assertTrue(
            self.db.set_item_metadata(new_image_id, timestamp="2026-03-25 09:00:00")
        )
        self.assertTrue(
            self.db.set_item_metadata(text_id, timestamp="2026-03-25 10:00:00")
        )

        manager = ExportImportManager(self.db)
        date_from = datetime.date(2026, 3, 25)
        json_path = os.path.join(self.tmpdir.name, "filtered.json")
        csv_path = os.path.join(self.tmpdir.name, "filtered.csv")
        md_path = os.path.join(self.tmpdir.name, "filtered.md")

        self.assertEqual(
            manager.export_json(json_path, filter_type="IMAGE", date_from=date_from), 1
        )
        self.assertEqual(
            manager.export_csv(csv_path, filter_type="IMAGE", date_from=date_from), 1
        )
        self.assertEqual(
            manager.export_markdown(md_path, filter_type="IMAGE", date_from=date_from),
            1,
        )

        with open(json_path, "r", encoding="utf-8") as fh:
            json_payload = json.load(fh)
        self.assertEqual(len(json_payload["items"]), 1)
        self.assertEqual(json_payload["items"][0]["timestamp"], "2026-03-25 09:00:00")
        self.assertIn("image_data_b64", json_payload["items"][0])

        with open(csv_path, "r", encoding="utf-8-sig") as fh:
            csv_text = fh.read()
        with open(md_path, "r", encoding="utf-8") as fh:
            md_text = fh.read()
        self.assertIn("IMAGE", csv_text)
        self.assertIn("[이미지 캡처]", csv_text)
        self.assertNotIn("image_data_b64", csv_text)
        self.assertIn("[이미지 캡처]", md_text)
        self.assertNotIn("image_data_b64", md_text)
        self.assertNotIn("visible-text", csv_text)
        self.assertNotIn("visible-text", md_text)

    def test_import_csv_skips_image_placeholder_rows(self):
        csv_path = os.path.join(self.tmpdir.name, "image-placeholder.csv")
        with open(csv_path, "w", encoding="utf-8-sig", newline="") as fh:
            fh.write("내용,유형,시간,고정,사용횟수\n")
            fh.write(
                '"[이미지 항목 - 바이너리 제외]",IMAGE,2026-04-01 10:00:00,아니오,0\n'
            )

        imported = ExportImportManager(self.db).import_csv(csv_path)

        self.assertEqual(imported, 0)
        self.assertEqual(self.db.get_items("", "전체"), [])

    def test_import_csv_restores_pinned_and_use_count(self):
        csv_path = os.path.join(self.tmpdir.name, "metadata.csv")
        with open(csv_path, "w", encoding="utf-8-sig", newline="") as fh:
            fh.write("내용,유형,시간,고정,사용횟수\n")
            fh.write("csv-meta,TEXT,2026-04-01 10:00:00,예,7\n")

        imported = ExportImportManager(self.db).import_csv(csv_path)

        self.assertEqual(imported, 1)
        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute(
                "SELECT pinned, pin_order, use_count FROM history WHERE content = ?",
                ("csv-meta",),
            )
            row = cursor.fetchone()
        self.assertEqual(row[0], 1)
        self.assertGreaterEqual(row[1], 0)
        self.assertEqual(row[2], 7)

    def test_import_json_normalizes_iso_timestamp_and_filters_correctly(self):
        json_path = os.path.join(self.tmpdir.name, "iso.json")
        payload = {
            "items": [
                {
                    "content": "iso-item",
                    "type": "TEXT",
                    "timestamp": "2026-04-10T10:00:00+09:00",
                }
            ]
        }
        with open(json_path, "w", encoding="utf-8") as fh:
            json.dump(payload, fh, ensure_ascii=False)

        imported = ExportImportManager(self.db).import_json(json_path)
        self.assertEqual(imported, 1)

        items = self.db.get_items("", "전체")
        self.assertEqual(items[0][3], "2026-04-10 10:00:00")

        filtered_path = os.path.join(self.tmpdir.name, "filtered.json")
        exported = ExportImportManager(self.db).export_json(
            filtered_path,
            date_from=datetime.date(2026, 4, 11),
        )
        self.assertEqual(exported, 0)

    def test_normalize_timestamp_preserves_wall_time_for_timezone_aware_input(self):
        self.assertEqual(
            ExportImportManager._normalize_timestamp("2026-04-10T10:00:00+09:00"),
            "2026-04-10 10:00:00",
        )
        self.assertEqual(
            ExportImportManager._normalize_timestamp("2026-04-10T01:00:00Z"),
            "2026-04-10 01:00:00",
        )

    def test_import_json_invalid_timestamp_falls_back_to_current_time(self):
        json_path = os.path.join(self.tmpdir.name, "invalid-timestamp.json")
        payload = {
            "items": [
                {
                    "content": "bad-time-item",
                    "type": "TEXT",
                    "timestamp": "not-a-real-date",
                }
            ]
        }
        before = datetime.datetime.now()
        with open(json_path, "w", encoding="utf-8") as fh:
            json.dump(payload, fh, ensure_ascii=False)

        imported = ExportImportManager(self.db).import_json(json_path)
        after = datetime.datetime.now()

        self.assertEqual(imported, 1)
        item = self.db.get_items("", "전체")[0]
        stored = datetime.datetime.strptime(item[3], "%Y-%m-%d %H:%M:%S")
        self.assertGreaterEqual(
            stored, before.replace(microsecond=0) - datetime.timedelta(seconds=1)
        )
        self.assertLessEqual(
            stored, after.replace(microsecond=0) + datetime.timedelta(seconds=1)
        )

    def test_file_path_status_helpers_report_missing_paths(self):
        existing_path = os.path.join(self.tmpdir.name, "exists.txt")
        missing_path = os.path.join(self.tmpdir.name, "missing.txt")
        with open(existing_path, "w", encoding="utf-8") as fh:
            fh.write("hello")

        paths = [existing_path, missing_path]
        self.assertTrue(describe_file_paths_with_status(paths).startswith("[누락 1]"))
        self.assertIn("사용 가능 1개, 누락 1개", build_file_paths_tooltip(paths))
        self.assertIn("사용 가능 1개, 누락 1개", build_file_paths_detail_text(paths))

    def test_execute_add_column_allows_duplicate_column_but_raises_other_operational_errors(
        self,
    ):
        conn = sqlite3.connect(":memory:")
        try:
            cursor = conn.cursor()
            cursor.execute(
                "CREATE TABLE history (id INTEGER PRIMARY KEY, pinned INTEGER DEFAULT 0)"
            )

            _execute_add_column(
                cursor, "ALTER TABLE history ADD COLUMN pinned INTEGER DEFAULT 0"
            )

            with self.assertRaises(sqlite3.OperationalError):
                _execute_add_column(
                    cursor, "ALTER TABLE missing_table ADD COLUMN value TEXT"
                )
        finally:
            conn.close()

    def test_rule_and_action_updates_respect_priority_order(self):
        self.assertTrue(self.db.add_copy_rule("trim", r"\s+", "trim"))
        self.assertTrue(
            self.db.add_copy_rule("replace", r"foo", "custom_replace", "bar")
        )
        rules = self.db.get_copy_rules()
        trim_id = next(rule[0] for rule in rules if rule[1] == "trim")
        replace_id = next(rule[0] for rule in rules if rule[1] == "replace")

        self.assertTrue(
            self.db.update_copy_rule(
                replace_id, "replace-updated", r"foo+", "custom_replace", "baz"
            )
        )
        self.assertTrue(self.db.update_copy_rule_priorities([replace_id, trim_id]))
        ordered_rules = self.db.get_copy_rules()
        self.assertEqual([rule[0] for rule in ordered_rules[:2]], [replace_id, trim_id])
        updated_rule = next(rule for rule in ordered_rules if rule[0] == replace_id)
        self.assertEqual(
            updated_rule[1:5], ("replace-updated", r"foo+", "custom_replace", "baz")
        )

        self.assertTrue(
            self.db.add_clipboard_action(
                "notify", r"foo", "notify", '{"message":"hello"}'
            )
        )
        self.assertTrue(
            self.db.add_clipboard_action("format", r"bar", "format_email", "{}")
        )
        actions = self.db.get_clipboard_actions()
        notify_id = next(action[0] for action in actions if action[1] == "notify")
        format_id = next(action[0] for action in actions if action[1] == "format")

        self.assertTrue(
            self.db.update_clipboard_action(
                format_id,
                "format-updated",
                r"bar+",
                "transform",
                '{"mode":"lower"}',
            )
        )
        self.assertTrue(
            self.db.update_clipboard_action_priorities([format_id, notify_id])
        )
        ordered_actions = self.db.get_clipboard_actions()
        self.assertEqual(
            [action[0] for action in ordered_actions[:2]], [format_id, notify_id]
        )
        updated_action = next(
            action for action in ordered_actions if action[0] == format_id
        )
        self.assertEqual(
            updated_action[1:5],
            ("format-updated", r"bar+", "transform", '{"mode":"lower"}'),
        )

    @unittest.skipUnless(HAS_CRYPTO, "cryptography not installed")
    def test_change_master_password_reencrypts_existing_vault_items(self):
        manager = SecureVaultManager(self.db)
        self.assertTrue(manager.set_master_password("OldPass!1"))
        encrypted = manager.encrypt("vault-secret")
        self.assertIsNotNone(encrypted)
        self.assertTrue(self.db.add_vault_item(encrypted, "secret"))

        self.assertTrue(manager.change_master_password("OldPass!1", "NewPass!2"))
        manager.lock()

        self.assertFalse(manager.unlock("OldPass!1"))
        self.assertTrue(manager.unlock("NewPass!2"))
        vault_items = self.db.get_vault_items()
        self.assertEqual(len(vault_items), 1)
        self.assertEqual(manager.decrypt(vault_items[0][1]), "vault-secret")

    @unittest.skipUnless(HAS_CRYPTO, "cryptography not installed")
    def test_unlock_failure_resets_vault_state(self):
        manager = SecureVaultManager(self.db)
        self.assertTrue(manager.set_master_password("OldPass!1"))

        self.assertFalse(manager.unlock("WrongPass!9"))
        self.assertFalse(manager.is_unlocked)
        self.assertIsNone(manager.fernet)
        self.assertIsNone(manager.encrypt("should-not-encrypt"))

    def test_has_master_password_requires_complete_bootstrap_settings(self):
        manager = SecureVaultManager(self.db)
        self.db.set_setting("vault_salt", "partial-only")

        self.assertFalse(manager.has_master_password())
        self.assertTrue(manager.is_configuration_corrupted())

    def test_reset_vault_clears_settings_and_items(self):
        manager = SecureVaultManager(self.db)
        self.db.set_setting("vault_salt", "salt-value")
        self.db.set_setting("vault_verification", "verification-value")
        self.assertTrue(self.db.add_vault_item(b"encrypted", "secret"))

        self.assertTrue(manager.reset_vault())
        self.assertFalse(manager.has_master_password())
        self.assertFalse(manager.is_configuration_corrupted())
        self.assertEqual(self.db.get_vault_items(), [])
        self.assertIsNone(self.db.get_setting("vault_salt"))
        self.assertIsNone(self.db.get_setting("vault_verification"))


class CoreDatabaseSearchTests(unittest.TestCase):
    def setUp(self):
        self.tmpdir = _workspace_tempdir()
        self.db_path = os.path.join(self.tmpdir.name, "clipboard_history_v6.db")
        self.db = ClipboardDB(db_file=self.db_path, app_dir=self.tmpdir.name)

    def tearDown(self):
        self.db.close()
        self.tmpdir.cleanup()

    def test_search_items_hits_tags_note_url_title(self):
        self.db.add_item("base-content", None, "TEXT")
        tags_only_id = self.db.add_item("tags-content", None, "TEXT")
        note_only_id = self.db.add_item("note-content", None, "TEXT")
        url_only_id = self.db.add_item("url-content", None, "LINK")

        self.db.set_item_tags(tags_only_id, "alpha, beta")
        self.db.set_note(note_only_id, "my-special-note")
        self.db.update_url_title(url_only_id, "example title keyword")

        by_tag = {row[0] for row in self.db.search_items("alpha")}
        by_note = {row[0] for row in self.db.search_items("special-note")}
        by_title = {row[0] for row in self.db.search_items("keyword")}

        self.assertIn(tags_only_id, by_tag)
        self.assertIn(note_only_id, by_note)
        self.assertIn(url_only_id, by_title)

        # Ensure punctuation-heavy queries do not crash (sanitized for FTS safety).
        weird = {row[0] for row in self.db.search_items('("alpha") -- !!')}
        self.assertIn(tags_only_id, weird)

    def test_search_items_uses_like_fallback_when_fts_returns_zero_rows(self):
        item_id = self.db.add_item("smartclipboard", None, "TEXT")

        rows = self.db.search_items("clip")

        self.assertEqual({row[0] for row in rows}, {item_id})
        self.assertFalse(getattr(self.db, "_last_search_fallback", True))
        self.assertFalse(getattr(self.db, "_last_search_used_fts", True))

    def test_fts_first_creation_backfills_existing_history_rows(self):
        self.db.close()
        if os.path.exists(self.db_path):
            os.remove(self.db_path)
        conn = sqlite3.connect(self.db_path)
        try:
            cursor = conn.cursor()
            cursor.execute(
                "CREATE TABLE history (id INTEGER PRIMARY KEY AUTOINCREMENT, content TEXT, image_data BLOB, type TEXT, timestamp TEXT)"
            )
            cursor.execute("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT)")
            cursor.execute(
                "INSERT INTO history (content, image_data, type, timestamp) VALUES ('legacybackfill row', NULL, 'TEXT', '2026-04-01 00:00:00')"
            )
            conn.commit()
        finally:
            conn.close()

        self.db = ClipboardDB(db_file=self.db_path, app_dir=self.tmpdir.name)

        rows = self.db.search_items("legacybackfill")
        self.assertEqual(len(rows), 1)
        self.assertTrue(getattr(self.db, "_last_search_used_fts", False))

    def test_core_and_legacy_app_directory_match(self):
        import smartclipboard_app.legacy_main_src as legacy_main_src

        self.assertEqual(get_core_app_directory(), legacy_main_src.get_app_directory())
        self.assertTrue(get_core_app_directory().endswith("smartclipboard_app"))

    def test_search_items_sets_fallback_flag_only_on_real_fts_error(self):
        item_id = self.db.add_item("alpha-note", None, "TEXT")
        with self.db.lock:
            cursor = self.db.conn.cursor()
            cursor.execute("DROP TABLE history_fts")
            self.db.conn.commit()

        rows = self.db.search_items("alpha")

        self.assertEqual({row[0] for row in rows}, {item_id})
        self.assertTrue(getattr(self.db, "_last_search_fallback", False))
        self.assertIsNotNone(getattr(self.db, "_last_search_error", None))

    def test_search_items_keeps_pinned_first(self):
        pinned_a = self.db.add_item("pinned-a", None, "TEXT")
        pinned_b = self.db.add_item("pinned-b", None, "TEXT")
        normal = self.db.add_item("normal", None, "TEXT")

        self.db.toggle_pin(pinned_a)
        self.db.toggle_pin(pinned_b)
        self.db.update_pin_orders([pinned_b, pinned_a])

        items = self.db.search_items("pinned")
        self.assertEqual([row[0] for row in items[:2]], [pinned_b, pinned_a])
        self.assertNotIn(normal, [row[0] for row in items])

    def test_search_items_uncategorized_filter(self):
        uncategorized_id = self.db.add_item("uncategorized-only", None, "TEXT")
        categorized_id = self.db.add_item("categorized-only", None, "TEXT")
        collection_id = self.db.add_collection("project")
        self.assertTrue(collection_id)
        self.assertTrue(self.db.assign_to_collection(categorized_id, collection_id))

        uncategorized_items = {
            row[0] for row in self.db.search_items("", uncategorized=True)
        }
        self.assertIn(uncategorized_id, uncategorized_items)
        self.assertNotIn(categorized_id, uncategorized_items)

        uncategorized_search = {
            row[0] for row in self.db.search_items("only", uncategorized=True)
        }
        self.assertIn(uncategorized_id, uncategorized_search)
        self.assertNotIn(categorized_id, uncategorized_search)

    def test_search_items_empty_query_supports_tag_and_collection_filters_together(
        self,
    ):
        target_id = self.db.add_item("target-item", None, "TEXT")
        tag_only_id = self.db.add_item("tag-only", None, "TEXT")
        collection_only_id = self.db.add_item("collection-only", None, "TEXT")

        collection_id = self.db.add_collection("work")
        self.assertTrue(collection_id)

        self.db.set_item_tags(target_id, "alpha")
        self.db.assign_to_collection(target_id, collection_id)

        self.db.set_item_tags(tag_only_id, "alpha")
        self.db.assign_to_collection(collection_only_id, collection_id)

        rows = self.db.search_items("", tag_filter="alpha", collection_id=collection_id)
        ids = {row[0] for row in rows}

        self.assertIn(target_id, ids)
        self.assertNotIn(tag_only_id, ids)
        self.assertNotIn(collection_only_id, ids)

    def test_search_items_empty_query_supports_tag_and_uncategorized_filters_together(
        self,
    ):
        target_id = self.db.add_item("target-uncategorized", None, "TEXT")
        categorized_id = self.db.add_item("categorized", None, "TEXT")
        no_tag_id = self.db.add_item("no-tag", None, "TEXT")

        collection_id = self.db.add_collection("project")
        self.assertTrue(collection_id)

        self.db.set_item_tags(target_id, "alpha")
        self.db.set_item_tags(categorized_id, "alpha")
        self.db.assign_to_collection(categorized_id, collection_id)

        rows = self.db.search_items("", tag_filter="alpha", uncategorized=True)
        ids = {row[0] for row in rows}

        self.assertIn(target_id, ids)
        self.assertNotIn(categorized_id, ids)
        self.assertNotIn(no_tag_id, ids)

    def test_search_items_empty_query_supports_bookmark_and_tag_filters_together(self):
        target_id = self.db.add_item("bookmark-target", None, "TEXT")
        unbookmarked_id = self.db.add_item("unbookmarked", None, "TEXT")
        wrong_tag_id = self.db.add_item("wrong-tag", None, "TEXT")

        self.db.set_item_tags(target_id, "alpha")
        self.db.toggle_bookmark(target_id)

        self.db.set_item_tags(unbookmarked_id, "alpha")
        self.db.set_item_tags(wrong_tag_id, "beta")
        self.db.toggle_bookmark(wrong_tag_id)

        rows = self.db.search_items("", tag_filter="alpha", bookmarked=True)
        ids = {row[0] for row in rows}

        self.assertIn(target_id, ids)
        self.assertNotIn(unbookmarked_id, ids)
        self.assertNotIn(wrong_tag_id, ids)

    def test_search_items_empty_query_uses_updated_timestamp_order(self):
        target_id = self.db.add_item("search-duplicate", None, "TEXT")
        other_id = self.db.add_item("search-other", None, "TEXT")

        self.assertTrue(
            self.db.set_item_metadata(target_id, timestamp="2000-01-01 00:00:00")
        )
        self.assertTrue(
            self.db.set_item_metadata(other_id, timestamp="2000-01-02 00:00:00")
        )
        self.assertEqual(self.db.search_items("")[0][0], other_id)

        updated_id = self.db.add_item("search-duplicate", None, "TEXT")

        self.assertEqual(updated_id, target_id)
        self.assertEqual(self.db.search_items("")[0][0], target_id)


if __name__ == "__main__":
    unittest.main(verbosity=2)
