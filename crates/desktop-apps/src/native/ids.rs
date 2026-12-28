// Table tags (stored on NSTableView.tag)
pub const T_MONTHLY: isize = 1;
pub const T_EXP: isize = 2;
pub const T_INC: isize = 3;
pub const T_INV: isize = 4;
pub const T_SNAP: isize = 5;
pub const T_FIRE_YEARS: isize = 6;
pub const T_GEAR_LIST: isize = 7;
pub const T_GEAR_COMPARE: isize = 8;
pub const T_GEAR_WORN: isize = 9;
pub const T_GEAR_MARGINAL: isize = 10;

// Shell / global commands
pub const CMD_SAVE: isize = 100;
pub const CMD_REFRESH: isize = 101;
pub const CMD_SIGN_OUT: isize = 102;

// Text field tags (handle_text_tag)
pub const TF_LOGIN_EMAIL: isize = 150;
pub const TF_LOGIN_PASSWORD: isize = 151;
pub const CMD_LOGIN_SUBMIT: isize = 152;

// In-Canada commands & text tags (1000..1999)
pub const IC_MILESTONE_POPUP: isize = 1100;
pub const IC_BACK_TODAY: isize = 1101;
pub const IC_CLEAR_PR: isize = 1102;
pub const TF_IC_PR_DATE: isize = 1103;
pub const IC_DISCARD: isize = 1104;
pub const TF_IC_ADD_DATE: isize = 1106;
pub const IC_ADD_AWAY: isize = 1107;
pub const IC_ADD_TRAVEL_DAY: isize = 1108;

// Budget commands & text tags (2000..2999)
pub const BUD_RANGE_SEG: isize = 2100;
pub const BUD_VIEW_SEG: isize = 2101;
pub const TF_BUD_CUSTOM_START: isize = 2102;
pub const TF_BUD_CUSTOM_END: isize = 2103;
pub const BUD_APPLY_CUSTOM: isize = 2104;

pub const LEDGER_ADD_EXP: isize = 2200;
pub const LEDGER_ADD_INC: isize = 2201;
pub const LEDGER_EDIT_EXP: isize = 2202;
pub const LEDGER_EDIT_INC: isize = 2203;
pub const LEDGER_BULK_EXP: isize = 2204;
pub const LEDGER_BULK_INC: isize = 2205;
pub const LEDGER_BEDIT_EXP: isize = 2206;
pub const LEDGER_BEDIT_INC: isize = 2207;
pub const LEDGER_DEL_EXP: isize = 2208;
pub const LEDGER_DEL_INC: isize = 2209;
pub const TF_SEARCH_EXP: isize = 2210;
pub const TF_SEARCH_INC: isize = 2211;
pub const LEDGER_COPY_EXP: isize = 2212;
pub const LEDGER_COPY_INC: isize = 2213;

pub const INV_ADD: isize = 2300;
pub const INV_EDIT: isize = 2301;
pub const INV_DEL: isize = 2302;
pub const INV_BULK: isize = 2303;
pub const INV_MASS: isize = 2304;
pub const SNAP_ADD: isize = 2305;
pub const SNAP_EDIT: isize = 2306;
pub const SNAP_DEL: isize = 2307;

pub const FIRE_VIEW_SEG: isize = 2400;
pub const FIRE_RESET_DEFAULTS: isize = 2401;
pub const FIRE_RUN_MC: isize = 2402;
pub const TF_FIRE_BASE: isize = 4100;

// Gear commands (3000..3999)
pub const GEAR_SET_POPUP: isize = 3000;
pub const GEAR_TAB_SEG: isize = 3001;
pub const GEAR_SET_NEW: isize = 3002;
pub const GEAR_SET_DUP: isize = 3003;
pub const GEAR_SET_UP: isize = 3004;
pub const GEAR_SET_DOWN: isize = 3005;
pub const GEAR_SET_RENAME: isize = 3006;
pub const GEAR_SET_DEL: isize = 3007;
pub const GEAR_SLOT_POPUP: isize = 3008;
pub const GEAR_ADD: isize = 3009;
pub const GEAR_EDIT: isize = 3010;
pub const GEAR_DEL: isize = 3012;
pub const GEAR_COPY_TO_TARGET: isize = 3013;
pub const GEAR_TARGET_MATRIX: isize = 3014;
pub const GEAR_PAYOFF_SEG: isize = 3015;
pub const GEAR_PANEL_SHEET: isize = 3016;
pub const GEAR_BUILD_POPUP: isize = 3017;
pub const GEAR_LEVEL_POPUP: isize = 3018;

// Gear edit sheet live tags (950..999)
pub const GS_FORM_EVENT_BASE: isize = 950;

// JSON commands (6000..6999)
pub const JSON_APP_POPUP: isize = 6000;
pub const JSON_FORMAT: isize = 6001;
pub const JSON_COPY: isize = 6002;
pub const JSON_PASTE: isize = 6003;

// Context menu command IDs (8000..8999) with optional representedObject string
pub const CTX_ROW_OPEN_EDIT: isize = 8000;
pub const CTX_LEDGER_DUPLICATE: isize = 8001;
pub const CTX_LEDGER_COPY_ROW: isize = 8003;
pub const CTX_INV_ADD_SNAP: isize = 8005;
pub const CTX_GEAR_TOGGLE_WORN: isize = 8010;
pub const CTX_GEAR_EDIT_ONE: isize = 8011;
pub const CTX_GEAR_DEL_ONE: isize = 8012;
pub const CTX_INV_EDIT_ONE: isize = 8013;
pub const CTX_INV_DEL_ONE: isize = 8014;
pub const CTX_SNAP_EDIT_ONE: isize = 8015;
pub const CTX_SNAP_DEL_ONE: isize = 8016;

// Table checkbox cell tag encoding
const CHECK_BASE: isize = 10_000_000;
pub fn check_tag(table_tag: isize, row: usize) -> isize {
    CHECK_BASE + table_tag * 1_000_000 + row as isize
}
pub fn decode_check_tag(tag: isize) -> Option<(isize, usize)> {
    if tag < CHECK_BASE {
        return None;
    }
    let rest = tag - CHECK_BASE;
    Some((rest / 1_000_000, (rest % 1_000_000) as usize))
}

pub const CMD_SHEET_OK: isize = 901;
pub const CMD_SHEET_CANCEL: isize = 902;
