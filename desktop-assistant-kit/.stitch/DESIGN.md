# Design System: lvsoso
**Project ID:** 14640719722101875733

## 1. Visual Theme & Atmosphere
**lvsoso** is a whisper-quiet, ultra-minimalist macOS floating command palette and quick AI assistant inspired by Spotlight and Raycast. The atmosphere is calm, airy, and icon-first — eliminating verbose prose, cramped dropdown lists, redundant status footers, and heavy nested borders. Every pixel serves fast keyboard-driven capture (text, pasted screenshots, and future voice input) and effortless reading across multiple languages (Simplified Chinese, English, and system-default locales). In the macOS menu bar, lvsoso appears purely as a clean monochrome geometric template icon — never raw text.

## 2. Color Palette & Roles
* **Deep Obsidian Slate (`#121417`)** — Primary floating window canvas background; calm, low-glare dark surface that sits naturally over any macOS workspace.
* **Charcoal Graphite (`#1A1D22`)** — Elevated surface for the unified bottom composer card, grouped settings containers, and floating dropdown menus.
* **Muted Slate (`#242830`)** — Interactive hover fills for icon buttons, user message bubbles, model selector pills, popover hover rows, and keyboard shortcut keycaps.
* **Whisper Divider (`#2A2F38`)** — Crisp hairline 1px borders used sparingly to define the unified composer, popovers, and grouped settings cards without visual heaviness.
* **Electric Mint Cyan (`#38D9B8`)** — Signature brand accent reserved for the subtle **lvsoso** mark, active focus glow, selected checkmark/dot, streaming indicator dot, and future voice-recording waveform.
* **Pure Alabaster (`#F4F6F8`)** — High-contrast primary action fill (circular Send button and primary Save button) paired with Deep Obsidian Slate (`#121417`) icons/labels.
* **Crisp Off-White (`#F0F2F5`)** — Primary typography color for assistant responses, headings, active menu items, and active input text.
* **Cool Pewter (`#9BA3AF`)** — Secondary typography color for user prompts, inactive icons, and compact metadata labels.
* **Dim Graphite (`#646C79`)** — Muted color for input placeholders, disabled states, subtle popover section headers, and shortcut keycaps.
* **Warm Amber (`#E5A93B`)** — Semantic warning color for compact stopped-generation badges and one-line hotkey conflict notices.
* **Soft Crimson (`#E5534B`)** — Semantic stop/destructive accent used for the active Stop generation button and hover state of attachment remove badges.

## 3. Typography Rules
* **Primary Sans-Serif (`Inter` with macOS `SF Pro` / `PingFang SC` system fallback):** Clean geometric readability with balanced CJK and Latin metrics for seamless multi-language switching.
  * **Brand Wordmark (`lvsoso`):** Lowercase, clean geometric medium/semi-bold (`500`–`600`), 13px–14px, subtle tight tracking. Never translated across locales.
  * **Panel & Section Titles:** Semi-bold (`600`), 13px–14px.
  * **Assistant Response Body:** Regular (`400`), 14px, generous `1.6` line-height for effortless scanning of multi-paragraph answers and lists.
  * **Popover Menu Items & Compact UI Labels:** Regular to Medium (`400`–`500`), 12.5px–13px — never heavy/oversized bold — with generous vertical row padding (`8px`–`10px`) so lists feel airy and effortless to scan.
  * **Micro Badges, Section Captions & Keycaps:** Medium (`500`), 11px, subtle muted contrast.
* **Monospace (`JetBrains Mono`):** Used exclusively for inline code, code blocks, model identifiers, API endpoints, and keyboard shortcut keycaps.

## 4. Component Stylings
* **Buttons:**
  * *Primary Action (Send / Save):* High-contrast circular (`28px`–`32px` diameter) or pill-shaped (`9999px` radius) Pure Alabaster (`#F4F6F8`) button with Deep Obsidian Slate icon. Switches to Soft Crimson (`#E5534B`) square-in-circle Stop button while streaming.
  * *Icon Toolbar Controls (New Chat, Settings, Copy, Retry, Attach, Voice Mic):* Ghost icon-only buttons (`28px × 28px`, `8px` softly rounded corners) in Cool Pewter (`#9BA3AF`) that brighten to Crisp Off-White (`#F0F2F5`) on Muted Slate (`#242830`) hover.
  * *Model Selector Pill:* Compact pill-shaped trigger (`9999px` radius) in Charcoal Graphite/Muted Slate with a subtle chevron, showing only the concise model name.
* **Cards/Containers:**
  * *Floating Panel:* Generously rounded native window corners (`16px` radius) on Deep Obsidian Slate (`#121417`) with a soft diffused drop shadow and whisper-thin outer edge (`#2A2F38`).
  * *Unified Composer Card:* Smoothly rounded container (`12px` radius) in Charcoal Graphite (`#1A1D22`) with a `1px` Whisper Divider border that subtly shifts toward Electric Mint Cyan (`#38D9B8`) on focus. Houses inline image thumbnail chips at the top, borderless text input in the middle, and an integrated action toolbar at the bottom.
  * *Airy Model Picker Popover:* Elevated Charcoal Graphite (`#1A1D22`) floating menu (`12px` radius, `1px` Whisper Divider border, diffused drop shadow) with `6px` outer padding, `8px 12px` row padding, concise 1-word section caption (`模型` / `Models`), clean monospaced model names with subtle Electric Mint Cyan checkmark, hairline divider, and concise bottom action (`自定义…` / `Custom…`) — never cramped or pure-black.
  * *Attachment Thumbnail Chip:* Compact `56px × 56px` softly rounded (`8px`) image preview thumbnail inside the composer with a tiny circular `×` remove badge overlaid at the top-right corner.
  * *Settings Groups:* Grouped macOS-style cards (`12px` radius) in Charcoal Graphite (`#1A1D22`) with clean hairline dividers between rows (covering Provider, Global Hotkey, and Language).
* **Inputs/Forms:**
  * *Chat Composer:* Borderless transparent textarea inside the Unified Composer Card so input, attachments, model picker, voice mic, and send button feel like one cohesive instrument.
  * *Settings Inputs:* Clean single-line dark fields (`8px` softly rounded corners) in Deep Obsidian Slate (`#121417`) inset within Charcoal Graphite cards, with concise i18n-friendly labels and inline icons (such as a small keychain lock icon for API keys).
  * *Hotkey Recorder:* Interactive pill-shaped keycap display (`⌥` + `Space`) that highlights when recording a new shortcut.
  * *Language Selector:* Compact macOS-style segmented control or pill dropdown (`跟随系统` / `中文` / `English`).

## 5. Layout Principles
* **Icon-First & Multi-Language Resilient:** Replace verbose text controls with clean icons and short 1–2 word labels so Chinese and English strings never wrap awkwardly or overflow buttons.
* **Airy Popover Rhythm:** Dropdown menus and popovers always have generous padding, relaxed row height (~34px), and crisp separation from the underlying panel so text never looks dense or collides with header elements.
* **Minimalist Tray Presence:** In the macOS menu bar, represent **lvsoso** with a crisp monochrome geometric spark glyph only (no Chinese text label like "助手").
* **Compact-to-Expanded Continuity:** The panel opens in a sleek, low-height floating composer state (~580px wide) and expands smoothly downward when a conversation starts, keeping the header slim (~40px) and the unified composer firmly anchored at the bottom.
* **Future-Ready Voice Slot:** Reserve a clean, quiet microphone icon button inside the bottom composer toolbar so future push-to-talk / ASR voice input integrates seamlessly.
