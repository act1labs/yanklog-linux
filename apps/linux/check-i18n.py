#!/usr/bin/env python3
"""Flag bare string literals in common UI calls. Run with python3 apps/linux/check-i18n.py."""

from pathlib import Path
import re

SOURCES = ("app.rs", "app/flatpak_update.rs", "app/profiles.rs", "focus_capture.rs")
UI_CALLS = {
    "title", "set_title", "set_subtitle", "set_label", "set_description",
    "set_text", "set_tooltip_text", "tooltip_text", "placeholder_text",
    "set_placeholder_text", "with_label", "Label::new", "Toast::new",
    "FileChooserNative::new", "from_strings", "set_name", "show_status",
    "show_error_dialog", "info_row", "preference_page", "preference_group",
    "preference_row", "link_row", "settings_note", "icon_action_button",
    "show_profile_form", "profile_dialog",
    "onboarding_page", "reason",
}
TRANSLATION_CALLS = {"tr", "trf", "i18n::backup_error"}
# Brand/license names, endonyms, punctuation, and layout of localized values.
LITERALS = {"yanklog", "MIT", "Flatpak", "Snap", "English", "Tiếng Việt",
            "?", "", "Ctrl+{}", "{} · {}", "{} · {}{}"}
TOKENS = re.compile(
    r'//[^\n]*|/\*.*?\*/|r\#".*?"\#|"(?:[^"\\]|\\.)*"'
    r"|'(?:[^'\\\n]|\\.)'|[a-zA-Z_]\w*(?:::\w+)*(?:!)?|[()\[\]{}]",
    re.DOTALL,
)


def unlocalized_literals(source):
    stack = []
    previous = ""
    for match in TOKENS.finditer(source):
        token = match.group()
        if token.startswith(("//", "/*")):
            continue
        if token in ("(", "[", "{"):
            stack.append(previous if token == "(" else "")
        elif token in (")", "]", "}"):
            stack.pop()
        elif token.startswith('"') and UI_CALLS.intersection(stack):
            value = token[1:-1]
            # Settings page icons and icon-action names are GTK identifiers.
            icon = (
                value.endswith("-symbolic")
                and {"preference_page", "icon_action_button"}.intersection(stack)
            )
            if not TRANSLATION_CALLS.intersection(stack) and value not in LITERALS and not icon:
                yield source.count("\n", 0, match.start()) + 1, token
        previous = token


def main():
    failures = []
    for name in SOURCES:
        source = (Path(__file__).resolve().parent / "src" / name).read_text(encoding="utf-8")
        failures.extend(f"{name}:{line}: {literal}" for line, literal in unlocalized_literals(source))
    if failures:
        raise SystemExit("Untranslated UI literals:\n" + "\n".join(failures))
    print("UI literal audit passed for " + ", ".join(SOURCES))


if __name__ == "__main__":
    main()
