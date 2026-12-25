set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a scene-add Intro
a track-add Bass
a track-add Lead
a device-insert 1 2 saturator
a device-insert 1 2 eq
a device-set-param 1 2 eq_low_cut enabled
a device-set-param 1 2 eq_low_cut_hz 60
a device-set-param 1 2 eq_bell1_db -- -7.5
a device-set-param 1 2 eq_bell1_q 3
a device-set-param 1 2 eq_high_shelf disabled
a device-set-param 1 3 sat_shape sine
a device-set-param 1 3 sat_drive_db 18
a device-set-param 1 3 sat_output_db -- -6
a device-set-param 1 3 sat_mix 0.5
a device-set-bypass 1 3 true
a device-insert 2 6 saturator
a device-insert 2 3 eq
a device-remove 2 3
a track-remove 2
a device-move 1 3 5
a undo
a undo
