# Requirement coverage

Every v1 requirement (F1–F25) and the automated tests that prove it. CI
runs all of them on every pull request and on main, on x86_64 and aarch64:
the workspace tests, the live tests on an isolated PipeWire
(`scripts/ci/live-pipewire.sh`; outside it they skip) and the systemd user
session (`scripts/ci/systemd-user.sh`). Test names are Rust test functions
anywhere in the workspace; a path is a CI script.

`cargo xtask coverage-check` (and the test
`every_requirement_has_a_test`) fails when a requirement has no row, a row
names no test, or a named test or script does not exist.

| Req | Requirement | Tests |
| --- | --- | --- |
| F1 | A Junction is a device every app sees | `live_smoke`, `every_audio_api_sees_a_junction`, `builds_adopts_and_cleans_up_a_junction` |
| F2 | Inputs: apps, devices, outputs, other Junctions | `nesting_four_deep_is_bit_exact`, `nesting_loops_are_refused_before_any_change`, `a_monitor_input_carries_what_an_output_plays`, `live_graph_changed_when_the_offer_changes`, `an_input_of_an_app_that_records_from_the_junction_feeds_back` |
| F3 | The Bus and its channels | `custom_links_place_an_input_on_chosen_bus_channels`, `the_bus_grows_by_a_pair_or_one_up_to_its_limit`, `removing_a_bus_channel_shifts_later_links` |
| F4 | Links between Inputs, the Bus and outputs | `custom_links_place_an_input_on_chosen_bus_channels`, `linking_adds_the_pair_to_the_ones_in_use`, `default_mapping`, `the_main_screen_routes_from_keyboard_pointer_and_switches` |
| F5 | Cable: one app to another | `cable_delivers_one_app_to_another_bit_exact`, `cable_targets_are_set_respected_and_returned` |
| F6 | Listen | `on_off_and_listen_channels`, `listen_default_follows_the_system_output` |
| F7 | Volumes and meters | `volumes_scale_the_audio`, `meters_levels_and_leaves_nothing_behind_when_paused`, `a_missing_node_costs_nothing` |
| F8 | On and off | `on_off_and_listen_channels`, `toggles_and_volumes_reach_the_right_part` |
| F9 | Back after login, PipeWire restart and a crash | `ten_junctions_restore_in_under_a_second`, `junctions_come_back_after_pipewire_restarts`, `scripts/ci/systemd-in-container.sh` |
| F10 | Re-linking apps and devices that come back | `relinks_on_churn_and_does_not_fight_overrides`, `a_device_that_comes_and_goes_is_relinked_every_time`, `an_app_restarting_under_a_reused_id_is_relinked` |
| F11 | Exclusive | `exclusive_takes_the_app_off_the_speakers_and_back`, `exclusive_moves_streams_to_the_gain_node_and_back` |
| F12 | The CLI | `commands_change_the_config_and_keep_comments`, `failures_have_codes_hints_and_exit_codes`, `exit_codes_follow_the_architecture` |
| F13 | Import of existing setups | `import_turns_null_sinks_and_loopbacks_into_junctions_and_cables` |
| F14 | Languages | `the_language_switches_in_place`, `messages_follow_the_language_and_json_stays_english`, `every_character_of_every_language_has_a_glyph` |
| F15 | Pro Audio | `a_pro_audio_input_waits_for_the_profile_then_takes_every_channel`, `pro_audio_is_offered_only_when_it_adds_inputs`, `ucm_cards_never_get_pro_audio` |
| F16 | Default devices and an app's microphone | `default_input_set_restored_and_cleared`, `a_junction_as_the_default_output`, `output_default_uses_the_junction_sink`, `mic_for_gives_an_app_the_junction_as_its_microphone` |
| F17 | Never fight other tools | `relinks_on_churn_and_does_not_fight_overrides`, `another_tool_removing_a_link_is_not_fought`, `foreign_link_on_the_same_ports_is_respected` |
| F18 | Bluetooth | `bluetooth_mics_carry_the_call_profile_warning`, `a_headset_mic_in_playback_mode_warns_about_the_call_profile`, `bluetooth_headsets_expose_a_virtual_mic_in_a2dp` |
| F19 | Doctor and the bug report | `a_healthy_system_passes_with_four_rows`, `an_asahi_mac`, `scrub_removes_personal_data`, `the_report_matches_the_golden_file` |
| F20 | Upgrade and teardown | `an_upgrade_reexecs_without_an_audio_gap`, `teardown_leaves_no_junc_object`, `pre_remove_tears_down_every_logged_in_session` |
| F21 | Omarchy | `an_omarchy_theme_switch_retints_live`, `a_new_omarchy_language_is_followed_live`, `install_adds_the_row_and_uninstall_removes_only_ours` |
| F22 | Hand edits of the config | `hand_edits_apply_live_and_bad_edits_keep_the_last_good_config`, `hand_edits_are_taken_or_rejected_with_a_position` |
| F23 | What is captured: tray and `junc watch` | `watch_reports_captured_apps`, `the_tray_says_what_is_captured_and_toggles_junctions` |
| F24 | Presets and templates | `export_and_import_round_trip_every_fixture_junction`, `every_builtin_template_validates_and_fills_into_a_valid_junction`, `templates_and_presets_make_junctions` |
| F25 | The agent skill | `the_skill_passes_skill_check`, `describe_matches_the_golden_file_and_apply_checks_revisions`, `live_dry_run_changes_nothing_and_doctor_is_happy` |

## Not covered live

CI has no sound hardware. These are proven on the mock graph, in the GUI
and by hand on the owner's laptop (B27), not on a live PipeWire:

- **F15**: a real Pro Audio profile switch. The mock graph covers the
  profile logic; the Komplete Audio 2 has no wider profile.
- **F18**: Bluetooth headsets. CI's PipeWire runs without bluez.

## Known issues found by these tests

- **PipeWire: a native client that closes its stream loses one quantum on
  a node linked to a monitor** (V7). A monitor Input is such a node: when
  an app using PipeWire's own API (`pw-cat`, `pw-play`, some games) ends
  its stream, about 20 ms of its last 50 ms do not reach the Junction.
  Recording the monitor with a stream loses nothing; PulseAudio clients
  (most desktop apps: browsers, Discord, players) lose nothing; other apps
  starting and stopping meanwhile lose nothing. It happens without JUNC
  too, with a plain null sink on PipeWire 1.6.12:
  `scripts/ci/with-pipewire.sh bench/validation/monitor-quantum/repro.sh`.
  Reported upstream:
  [pipewire#5638](https://gitlab.freedesktop.org/pipewire/pipewire/-/work_items/5638).
  `a_monitor_input_carries_what_an_output_plays` plays through
  PulseAudio and checks bit-exact to the end.
