# Parity sign-off (slice 12)

The ook-reader inventory's §1 ([`research/inventory-ook-reader.md`](https://github.com/dimaportenko/ook/blob/research/inventory-ook-reader/research/inventory-ook-reader.md), branch `research/inventory-ook-reader`), item by item, marked against what Ook does at the final pin. Spec: [#300](https://github.com/dimaportenko/ook/issues/300). This file is written by an agent (#303); the user's walk (#304) fills the **Person** column's checks and signs the bottom.

- **Pin under test:** Ook `450515b`, Rune `47afa67` (rune#7951's drain rule, #306; Rune's unused default features trimmed, #308).
- **Marks:** **same** (as ook-reader), **changed** (by a named decision), **gain** (Ook does more), **cut** (on the cut list).
- **How the evidence was checked:** every test named below was found by name in the tree at `450515b` and read **ok** in `just check` run at that commit (fmt, clippy `-D warnings`, `cargo test --workspace`: 937 passed, 39 ignored, 0 failed; the iOS-simulator build; the iOS launch-path stack at 288 KB and 47 KB against its 512 KB budget). A name that matched twice (a test in two files) is listed with both files. To re-check, run `just check` and search its output for each name; nothing in this file runs in CI.
- **VoiceOver is skipped:** paused since slice 11 (`docs/agents/delegating.md`). Every VoiceOver-by-ear item is **skipped: paused, not verified by ear**. The headless a11y goldens and the simulator's iOS tree (below) still count, since they aren't VoiceOver checks.
- **The user's books, library and keychain were never used** to fill this in (see "How it was filled in").

Where a row says "no headless seam", Rune keeps the API crate-private or the check is the host's (a real window, AppKit, UIKit), so only the walk covers it. Test files are under `crates/ook-ui/tests/app/` (`ook-ui`), `crates/ook-core/src/` (`ook-core`) and `crates/ook-layout/tests/layout/` (`ook-layout`).

## The table

### Library

| Inventory §1 item | Ook | Evidence (agent) | Person (#304) |
|---|---|---|---|
| Cover grid, sorted by last opened or added; opening floats a book to the top | **same** (slice 4) | `opening_floats_book_to_top` ([library.rs](../crates/ook-ui/tests/app/library.rs)); `opening_a_book_floats_it_to_the_top_of_the_list` ([ook-core library tests](../crates/ook-core/src/library/tests.rs)); [`a11y/library.json`](../crates/ook-ui/tests/golden/a11y/library.json) (`a11y_library`); [snap `library.png`](parity-signoff/library.png) | Mac 1; iPhone 1 |
| Import one or many EPUBs (desktop file input, iOS document picker) | **same** (slice 4): Rune's file dialog on both | `import_shows_book_in_grid`, `batch_import_reports_failures`, `cancelled_picker_imports_nothing` (library.rs) | Mac 2 (Add 3 files through the open panel); iPhone 7 |
| Managed copy `<uuid>.epub` and cover; re-importing upserts and keeps the position | **same** (slice 4, ADR-0006) | `import_opens_from_managed_copy_after_source_is_deleted`, `the_upsert_key_is_the_canonical_source_path`, `reimport_keeps_the_reading_position`, `reimport_replaces_the_managed_copy_without_leaking_the_old_file`, `import_writes_a_cover_file_next_to_the_managed_copy`, `reimport_replaces_the_cover_without_leaking_files`, `import_stamps_added_at_and_reimport_preserves_it` (ook-core library tests); `reimport_does_not_duplicate` (library.rs) | — |
| Batch status "Imported N books[, M failed]" | **same** (slice 4) | `add_all_counts_every_source_and_keeps_going_past_a_bad_one` (ook-core); `batch_import_reports_failures`, `a_file_that_panics_the_importer_fails_alone` (library.rs) | Mac 2 ("Imported 3 books"); iPhone 7 ("Imported 1 book") |
| Edit mode, per-book delete with a confirm; removal cascades and tolerates a missing file | **same** (slice 4) | `delete_requires_confirm`, `delete_works_with_missing_file`, `escape_cancels_delete_then_leaves_edit_mode`, `edit_mode_cover_tap_does_not_open` (library.rs); `removing_a_book_cascades_to_its_position`, `remove_deletes_the_cover_file_too`, `remove_succeeds_when_the_managed_copy_is_already_missing` (ook-core); [`a11y/library_edit.json`](../crates/ook-ui/tests/golden/a11y/library_edit.json) (`a11y_library_edit`) | iPhone 9 |
| Placeholder cover (title, author) | **same** (slice 4) | `placeholder_cover_shows_title_and_author`, `undecodable_cover_shows_placeholder` (library.rs); [snap `library.png`](parity-signoff/library.png) (the walk library has two coverless books: *Links* and *Embedded fonts*) | Mac 1 |
| Covers served by bare file name only (path-traversal guard) | **changed**: no web route to guard; rows hold bare names and the core refuses anything else (ADR-0006) | `stored_names_must_be_bare_file_names` (ook-core) | — |
| Settings button opens the Settings screen ("Reader theme", "AI") | **same**, plus Acknowledgements (slice 8, #206) | `settings_screen_opens_from_library_and_back`, `settings_lists_ai_between_reader_theme_and_acknowledgements` (settings_screen.rs, ai_settings.rs); [`a11y/settings.json`](../crates/ook-ui/tests/golden/a11y/settings.json) (`a11y_settings`); [`a11y/settings_ai.json`](../crates/ook-ui/tests/golden/a11y/settings_ai.json) (`a11y_settings_ai`); [snap `settings.png`](parity-signoff/settings.png), `settings-ai.png` | Mac 11 |

### Reader

| Inventory §1 item | Ook | Evidence (agent) | Person (#304) |
|---|---|---|---|
| Paginated reading; per-chapter "N of M" (or "…" until the count is known) | **same** (slices 1, 3), our own layout (ADR-0001) | `the_page_label_waits_for_a_real_count` (ook-core `reader.rs`); `page_of_anchor_of_is_identity`, `anchor_survives_relayout`, `pages_tile_the_chapter` (ook-layout, property tests); the layout goldens (`red_headed_league_p1_day.png`, `giant_paragraph_p3_day.png`, `inline_features.png`) under [`ook-layout/tests/golden/`](../crates/ook-layout/tests/golden/); [snap `book.png`](parity-signoff/book.png) | — |
| Turns: ←/→ keys, prev/next buttons, swipe, horizontal trackpad and wheel | **changed**: no visible prev/next buttons; edge taps and clicks, keys, swipe, trackpad and wheel (#12, #198); turn buttons for VoiceOver only (#220) | `key_turns_forward_and_back`, `edge_click_turns`, `edge_tap_turns` (headless.rs); `trackpad_swipe_turns_once`, `wheel_turns_once_per_40pt`, `wheel_quiet_is_between_the_events_own_times`, `vertical_wheel_and_swipe_leave_the_page` (wheel.rs); `swipe_from_edge_zone_turns_once`, `flick_turns_and_a_slow_short_drag_does_not` (turns.rs); `turn_buttons_do_not_take_taps` (voiceover.rs) | Mac 4 (keys, edges, trackpad, wheel); iPhone 10 |
| Turns roll over chapter boundaries (next → first page; prev → previous chapter's last page); nothing at the book's start or end | **same** (slice 3). Slice 1's test `no_turn_past_chapter_ends` was renamed `no_turn_past_book_ends` by #12 (see finding 1, [#312](https://github.com/dimaportenko/ook/issues/312)) | `turn_forward_across_chapter_lands_on_first_page`, `turn_back_across_chapter_lands_on_last_page`, `no_turn_past_book_ends` (headless.rs); `page_nav_rolls_over_chapter_boundaries`, `no_turn_past_book_ends` (ook-core `nav.rs`); `swipe_across_chapter_lands_on_first_page`, `swipe_at_book_ends_rubber_bands` (turns.rs) | Mac 5; iPhone 6 |
| Chapter slide transition (240–300 ms) with a preloaded neighbour | **changed**: one page strip and one spring, with the neighbour kept laid out (#12) | `tap_turn_slides_and_stops_animating`, `model_tracks_the_drawn_strip`, `turn_is_continuous_across_accept`, `retarget_mid_flight` (turns.rs); `turn_into_unlaid_neighbour_completes`, `mounted_pages_span_the_boundary` (headless.rs) | — |
| A drag follows the finger, then settles or cancels | **same** (slice 5) | `drag_turn_settles_and_stops_animating`, `cancelled_swipe_springs_back`, `selection_vetoes_swipe`, `mouse_drag_never_moves_the_strip` (turns.rs) | iPhone 10 |
| Reduced motion | **same** (slice 5, #135) | `reduced_motion_snaps_but_drag_follows` (turns.rs, wheel.rs), `reduced_motion_lands_taps_and_keys_at_once` (turns.rs) | iPhone 11 |
| A tap toggles the chrome | **changed**: the chrome is always shown, and a centre tap does nothing (#198) | `centre_tap_does_nothing_and_the_chrome_stays` (headless.rs); [`a11y/book_page.json`](../crates/ook-ui/tests/golden/a11y/book_page.json) (`a11y_book_page`) | — |
| A loading spinner until the first `ready:` | **changed**: "Opening…" after ~300 ms, never for a quick open (#130) | `opening_shows_at_300ms_of_loading_and_the_page_replaces_it`, `quick_open_never_shows_opening_and_leaves_no_wake` (opening.rs) | — |
| Internal links and fragments | **same** (slice 7) | `noteref_jumps_to_target_page`, `link_jump_to_every_chapter_lands`, `missing_fragment_lands_on_document_start`, `link_jump_sets_reading_position` (links.rs); `resolves_contents_link_to_doc_and_fragment`, `a_link_target_decodes_and_trims_before_matching_the_spine` (ook-core `epub.rs`) | Mac 8 (the noteref "1") |
| External links ignored | **gain**: they open in the browser (#17) | `external_link_opens_via_platform`, `mailto_opens_via_platform`, `unsupported_scheme_opens_nothing` (links.rs) | Mac 8; iPhone 12 |
| ToC popover: depth-tagged list, current entry, jump with a fragment; the chapter label is the ToC label, else "Chapter N of M" | **same** (slice 3) | `the_toc_flattens_to_a_depth_tagged_list_in_reading_order`, `the_current_chapter_is_the_first_entry_naming_its_document`, `an_entry_naming_no_spine_item_is_dropped` (ook-core `toc.rs`); `toc_jump_with_fragment`, `toc_opens_on_current_entry`, `chapter_label_follows_toc`, `no_toc_button_without_entries` (headless.rs); `the_chapter_label_prefers_the_toc_entry_over_the_ordinal` (ook-core `reader.rs`) | iPhone 5 |
| Position saved per settled turn as (spine, anchor), restored on open | **same** (slice 4); the anchor is `path:offset` (ADR-0003), a text anchor that survives reflow | `position_survives_restart`, `reopen_restores_page`, `reopen_at_a_new_page_height_lands_on_the_same_text`, `stale_position_opens_at_chapter_start`, `resize_writes_no_position` (library.rs); `position_round_trips_and_latest_save_wins` (ook-core); `text_anchor_round_trips`, `text_anchor_rejects_malformed` (ook-core `anchor.rs`) | Mac 3; iPhone 8 |
| Reading settings: 3 themes, 5 fonts, size, line height, margins, line length; persisted; a live reflow keeps the anchor | **same** (slice 8); the fonts are bundled faces (#18) | `the_font_size_steps_and_clamps`, `the_line_height_steps_and_clamps`, `the_page_margins_step_and_clamp`, `the_measure_steps_and_clamps` (ook-core `settings`); `font_size_change_keeps_anchor`, `font_choice_change_keeps_anchor`, `stepper_disables_at_its_limit`, `typography_change_never_draws_a_blank_page` (typography.rs); `theme_change_swaps_page_and_chrome_in_one_frame`, `settings_persist_across_restart`, `chrome_follows_theme` (theme.rs); the goldens `p1_night_literata.png`, `p1_sepia_fira.png`, `p1_day_charter_large.png`; [`a11y/reading_settings_panel.json`](../crates/ook-ui/tests/golden/a11y/reading_settings_panel.json) (`a11y_reading_settings_panel`); [snap `library-book-panel.png`](parity-signoff/library-book-panel.png) | Mac 6; iPhone 14 |
| The reading settings drawer also edits the book's prompt template ("Following global" / "Custom template" / "Use global") | **same** (#249) | `book_template_follows_global_until_edited`, `use_global_clears_override`, `book_template_keys_never_turn_the_page`, `loose_book_has_no_book_template` (book_template.rs) | iPhone 17, 18 (the editors) |
| iOS safe areas | **same** (slices 2, 3) | `safe_area_insets_the_page`, `rotation_keeps_anchor` (headless.rs); `library_reflows_on_rotation` (library.rs). No headless seam for the real insets | iPhone 2, 4 |
| macOS window frame autosave | **same** (slice 4): `ook-main`, asked of Rune's frame autosave (by hand: Mac 9) | `no_path_opens_the_library`, `a_path_opens_a_loose_book_beside_the_library` ([`apps/macos/src/main.rs`](../apps/macos/src/main.rs): the launch asks for the `ook-main` autosave). No headless seam for AppKit's own save | Mac 9 |
| Selection (native in WebKit) and taking the selection for chat | **changed**: our own selection model, Rune's handles and edit menu with Copy, Look Up, Search Web and Ask AI (slices 9, 11) | `drag_selection_across_blocks_reads_source_text`, `copy_of_hyphenated_word_is_whole` (headless.rs); `double_tap_selects_word`, `double_click_selects_word`, `three_quick_edge_taps_select_then_clear`, `selection_maps_to_anchor_range`, `selection_range_survives_relayout` (selection.rs); `selection_menu_offers_copy`, `selection_menu_offers_look_up_and_search_web` (selection.rs); `selection_menu_ask_ai_sends_the_selection` (chat_passage.rs); `copy_from_a_reply` (chat_panel.rs) | Mac 7; iPhone 15 |

### AI chat

The chat rows were walked in #272 at Rune `c329937`, before the bump. The new pin gets the smoke checks only (Mac 10, iPhone 19). Mac 10b and iPhone 20 are #306's skipped-gate checks.

| Inventory §1 item | Ook | Evidence (agent) | Person (#304) |
|---|---|---|---|
| Ask AI takes and clears the selection; the template is `{title} {author} {chapter} {selection}`, Ukrainian default, 4,000-char cap, book → global → default | **same** (slices 10, 11); also in the selection menu (#264 decision 1) | `ask_ai_takes_and_clears_passage`, `ask_ai_without_selection_opens_empty_chat`, `ask_ai_uses_the_book_s_template`, `a_long_passage_is_cut_at_4000_chars` (chat_passage.rs); `default_template_is_ook_readers_word_for_word` (ook-core `ai.rs`); `the_effective_prompt_template_is_the_default_when_nothing_is_set`, `a_saved_global_prompt_template_is_effective_and_survives_reopening` (ook-core library tests); `global_template_reset`, `template_survives_restart` (ai_settings.rs) | iPhone 19 (Ask AI from the chrome and from the edit menu) |
| Streaming over SSE, Thinking vs text, Stop, Reset, Enter sends (not Shift+Enter, not during IME), Markdown replies | **same** (slice 11), with #264's decisions | `stream_appends_and_settles`, `the_reply_shows_thinking_first` (chat.rs); `stop_keeps_partial`, `reset_clears_the_chat`, `enter_shift_enter_and_ime`, `reply_renders_markdown`, `error_shows_inline` (chat_panel.rs); `streaming_lets_the_ios_display_link_rest`, `streaming_lets_the_ios_display_link_rest_at_60_hz` (chat.rs: the 1/30 s drain against Rune's link rule at 120 and 60 Hz); the real-provider transcripts are replayed under `crates/ook-ai/tests/transcripts/`; [`a11y/chat_panel.json`](../crates/ook-ui/tests/golden/a11y/chat_panel.json) (`a11y_chat_panel`) | Mac 10 (one real question); iPhone 19 |
| Model picker saved; falls back when the saved model is no longer offered | **changed**: it falls back to Luna, the first catalogue entry (#244 decision 2) | `picker_lists_models_grouped_by_provider`, `picking_a_model_saves_it`, `the_next_message_uses_the_new_model` (chat_model.rs); `the_default_chat_model_is_luna`, `the_catalogue_offers_luna_then_gemini_flash_lite_then_flash` (ook-core `ai.rs`); `a_pick_the_catalogue_no_longer_offers_falls_back_to_the_default`, `the_chosen_chat_model_round_trips_and_the_latest_pick_wins` (ook-core) | — |
| API keys in the OS keychain; *Key set* / *Not set* / *Secret store unavailable*; Save / Forget | **same** (slice 10), through Rune's `credentials` (ADR-0007); the keychain is never read at launch | `save_and_forget_key`, `saved_key_is_trimmed`, `key_status_unavailable_disables_save_and_forget`, `launch_never_reads_the_keychain`, `key_field_is_secure_and_never_in_the_tree`, `gemini_key_saves_and_forgets_on_its_own` (ai_settings.rs); `launch_starts_no_chat_runtime` (chat.rs); `saving_a_key_stores_it_trimmed_and_hands_it_back`, `each_provider_keeps_its_key_in_its_own_entry` (ook-core `secrets`). The real keychain was walked in #252 | iPhone 16 (secure entry) |
| Settings screen sections "Reader theme" and "AI" | **same**, plus Acknowledgements | as the Library row above | Mac 11 |

### Smoke checks (#306)

| Inventory §1 item | Ook | Evidence (agent) | Person (#304) |
|---|---|---|---|
| Smoke checks after the Rune bump: windowing, IME and accents, the status-bar tap (#306) | **same** (Rune's own AppKit windowing and text input; rune#7461's status-bar scroll) | no headless seam | Mac 10b; iPhone 20 (smoke: windowing, IME, status-bar tap, #306) |

### Accessibility

| Inventory §1 item | Ook | Evidence (agent) | Person (#304) |
|---|---|---|---|
| Labelled icon buttons, `role=status`, the standby frame hidden | **skipped: paused, not verified by ear** (#298). The tree itself is checked headlessly and in the simulator | the ten a11y goldens under [`ook-ui/tests/golden/a11y/`](../crates/ook-ui/tests/golden/a11y/) (`a11y_library`, `a11y_library_edit`, `a11y_book_page`, `a11y_book_page_after_turn`, `a11y_image_page`, `a11y_reading_settings_panel`, `a11y_reading_settings_panel_over_a_loose_book`, `a11y_settings`, `a11y_settings_ai`, `a11y_chat_panel`); the simulator's iOS trees, below; `next_page_action_turns_and_announces`, `turn_announces_page_and_chapter` (voiceover.rs) | **skipped** |

### Data

| Inventory §1 item | Ook | Evidence | Person |
|---|---|---|---|
| ook-reader's data (library, positions, settings, templates, chat model, keys) | **cut for now**: the import is a candidate after parity ([#300](https://github.com/dimaportenko/ook/issues/300), "Deferred: the import") | — | — |

### Not in ook-reader (the inventory's "Not implemented")

Per-book and overall progress, hiding the macOS title bar, and a spine navigation UI stay **cut** (the cut list in `docs/slices-to-parity.md`). External links are a **gain** (above). Sync, annotations, search and bookmarks never existed in ook-reader.

### Beyond §1: Ook.app

`just bundle-macos` builds `target/bundle/Ook.app`, which ook-reader (a `dx` dev build) never had: **gain** (slice 4, ADR-0004). Walked once at Mac 12; built here and not opened (see "How it was filled in").

## The simulator's iOS accessibility trees

Not VoiceOver. `Ook iPhone 16 Pro` (iOS 27.2), the signed Debug build of `450515b` (`just sim-signed`), read with `idb ui describe-all` and compared with the headless goldens.

Read for six screens (the chat's idle state included), in the walk library's public-domain books. Listings with every key, role, label and frame: [`docs/parity-signoff/ios-trees.txt`](parity-signoff/ios-trees.txt). The chat was the signed build's, with a made-up key that was never sent (*Not set* was checked first, *Key set* then *Not set* after Forget).

| Screen | Golden compared | Result |
|---|---|---|
| Library | [`a11y/library.json`](../crates/ook-ui/tests/golden/a11y/library.json) | Every key, role and label matches (`library-add`, `library-title`, `edit-toggle`, `library-settings`, `cover-N` "Open <title>"). *The Time Machine* isn't listed: it's below the fold. Gap: the containers (`library`, `library-header`, `library-grid`) aren't in the list ([#311](https://github.com/dimaportenko/ook/issues/311)) |
| A book page | [`a11y/book_page.json`](../crates/ook-ui/tests/golden/a11y/book_page.json) | Chrome buttons, `turn-previous`/`turn-next` and the paragraphs match. Gaps: the `page-N` document "Page N of M" and the toolbar aren't listed ([#311](https://github.com/dimaportenko/ook/issues/311)); right after a book opens, `chrome-settings` reports `toc`'s frame (x 322, not 282) until the panel is toggled ([#310](https://github.com/dimaportenko/ook/issues/310)) |
| Reading settings panel | [`a11y/reading_settings_panel.json`](../crates/ook-ui/tests/golden/a11y/reading_settings_panel.json) | All keys match: theme and font triggers, the four steppers with their values, the "This book" group (heading, status, "Use global", editor, hint). The editor reads *TextArea*, with no text-field role ([#275](https://github.com/dimaportenko/ook/issues/275), known) |
| Settings (narrow) | no narrow golden (the golden is the wide sidebar layout); `settings_screen_narrow_opens_one_section` covers it | The list shows `section-reader-theme`, `section-ai`, `section-acknowledgements`, the back button and the stamp, as the narrow layout should |
| Settings › AI | [`a11y/settings_ai.json`](../crates/ook-ui/tests/golden/a11y/settings_ai.json) | All section keys match, with *Not set*; after Save, *Key set* and `openai-key-forget`. Gap: `openai-key-save` keeps its old frame, over Forget ([#310](https://github.com/dimaportenko/ook/issues/310)); the fields read *TextArea*, not secure ([#275](https://github.com/dimaportenko/ook/issues/275), known) |
| Chat panel, idle | [`a11y/chat_panel.json`](../crates/ook-ui/tests/golden/a11y/chat_panel.json) | `chat-title`, `chat-model-trigger`, `chat-close`, the composer `input`, `chat-reset` and `chat-send` match; the golden's messages are replaced by `chat-empty` ("No messages yet."), as expected. A settled reply's text missing from the list is #293 (known) |

A headless-only name differs by design: `settings-back` reads "Back to settings" on the phone's drill-down and "Back to library" in the wide golden.

## After parity (none blocks; decision 3 of #300)

| Issue | Why it isn't a blocker |
|---|---|
| [#290](https://github.com/dimaportenko/ook/issues/290), [#291](https://github.com/dimaportenko/ook/issues/291), [#292](https://github.com/dimaportenko/ook/issues/292), [#297](https://github.com/dimaportenko/ook/issues/297) | Chat timing budgets #271 missed. The user deferred them |
| [#275](https://github.com/dimaportenko/ook/issues/275), [#293](https://github.com/dimaportenko/ook/issues/293) | VoiceOver gaps. VoiceOver checks are paused (#298), so they can't be verified |
| [#287](https://github.com/dimaportenko/ook/issues/287) | The chapter label on 320 pt phones. The user's phone is 390 pt |
| [#197](https://github.com/dimaportenko/ook/issues/197), [#233](https://github.com/dimaportenko/ook/issues/233) | Memory improvements, not behaviour |
| [#309](https://github.com/dimaportenko/ook/issues/309) | A binary-size experiment on Rune's default features (#308 trimmed the rest). Not behaviour |
| [#310](https://github.com/dimaportenko/ook/issues/310), [#311](https://github.com/dimaportenko/ook/issues/311) | iOS tree gaps, seen in the simulator only (VoiceOver is paused) |
| [#312](https://github.com/dimaportenko/ook/issues/312) | Docs only |
| The import from ook-reader | The user doesn't need their old data moved for now. Its design and three findings are in #300's "Deferred: the import" |

## Open decisions and the sign-off box

The user settled #300's five decisions ("confirm"), so nothing is open there. What the walk (#304) asks:

- **Judge:** is there anything ook-reader did that Ook doesn't, that isn't in the cut list or a named decision? Send a one-liner.
- **Any item above that should block?** Say which. By default none does.
- **Sign-off:** a comment on #304: `parity reached, VoiceOver not verified by ear`, once every walk step passes and the list above is accepted.

### Signed

**Parity reached, VoiceOver not verified by ear.** Signed by the user on [#304](https://github.com/dimaportenko/ook/issues/304) on 2026-12-16, at Ook `450515b` (Rune `47afa67`), after both walks passed (Mac: "mac walk lgtm"; iPhone, 20 items: "phone walk 304 lgtm"). Retro: [#300](https://github.com/dimaportenko/ook/issues/300).

Accepted as after parity, none blocking: #290, #291, #292, #297, #275, #293, #287 (fixed by slice 13, #334), #197, #233, #309, #310, #311, and the import from ook-reader. #289's ≤ 30 frames budget counts the stream only, not the chat panel's opening second (the user, on #289, 2026-12-17), so it passes.

## Findings

Each is an issue (not fixed here), none blocks parity.

1. [#312](https://github.com/dimaportenko/ook/issues/312): slice 1's `no_turn_past_chapter_ends` was renamed `no_turn_past_book_ends` by #12, with a comment in the test but no supersede note in `docs/slices-to-parity.md`. The table uses the new name, which passes. Docs only.
2. [#310](https://github.com/dimaportenko/ook/issues/310): the iPhone's accessibility tree keeps a moved element's old frame: "Reading settings" over "Table of contents" right after a book opens, and "Save" over "Forget" after a key is saved. Simulator only; the device wasn't read.
3. [#311](https://github.com/dimaportenko/ook/issues/311): the iOS list omits the page's "Page N of M" and the containers the headless goldens have.

Known and not refiled: [#275](https://github.com/dimaportenko/ook/issues/275) (text fields have no text-field or secure role on iOS) and [#293](https://github.com/dimaportenko/ook/issues/293) (a settled chat reply's text isn't in the iOS list).

Rows with **no headless seam** (the walk covers them alone): the window frame's AppKit save, the real safe-area insets, the real trackpad and the open panel. Every other row has a named test that passes.

Not a finding of this ticket, but seen: at `450515b` the `ook-ui` app test binary took 21 s in `just check`, over `CODING_STANDARDS.md`'s "about 10 s" for the whole run. Other agents' builds were running at the same time, so it isn't a measurement.

## What #303 set up for the walk

- **Builds at `450515b`:** `just check` passes (above). The `just walk` release build (`OOK_DEV_BUILD=1 cargo build --release -p ook-macos` in the `ook-walk` worktree, the script's own steps without its final `cargo run`, which opens a window) built and carries the `450515b` stamp. `just bundle-macos` built and signed `target/bundle/Ook.app` (no stamp, as a release build); neither was run.
- **The Mac's walk library** (`../ook-walk-data`, seven books, two positions) and **Add folder** (`../ook-walk-add`, three books): listed in #304's "Before you start".
- **The iPhone: not done.** The phone wasn't lent, so the Debug install over the old build, its stamp check, and the walk books in `com.dimaportenko.ook.dev` (by the probe's `OOK_PROBE_IMPORT` route) wait for #302 to hand it back. #304's "Before you start" says the iPhone half isn't ready.

## How it was filled in

- **Tests:** names read from the tree at `450515b` and matched against `just check`'s output at that commit.
- **Libraries:** the Mac's walk library (`../ook-walk-data`) and Add folder (`../ook-walk-add`) were seeded from `fixtures/` and `just corpus` books only (public domain or CC0).
- **Simulator:** a temporary data folder, a made-up key (`sk-test`, never sent, forgotten after), no real keychain.
- **No user book, key, keychain item or real window** was used, opened, listed or captured. `--snap` renders headlessly; Ook.app was built and never opened; `just walk` was built and never run.
