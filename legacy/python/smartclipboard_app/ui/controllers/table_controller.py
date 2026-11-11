"""Compatibility facade for the history/table controller."""

from __future__ import annotations

from smartclipboard_app.features.history.controller import (
    HistoryController as TableController,
)

__all__ = ["TableController"]
