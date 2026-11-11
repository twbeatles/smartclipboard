"""Automation feature package for clipboard actions."""

from .fetch_title import HAS_WEB, extract_first_url
from .manager import ClipboardActionManager

__all__ = ["ClipboardActionManager", "HAS_WEB", "extract_first_url"]
