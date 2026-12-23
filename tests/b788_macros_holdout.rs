//! Holdout, P2-P4 batch, key-level macros (#795). Expected buffers come from hx 25.07.1.

#[path = "b788/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod b788;
#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;

use b788::assert_keys;

#[test]
fn test_795_yanked_named_keys_insert_text() {
    assert_keys(
        "i<lt>a<gt><esc>\nzz\n",
        "x_\"ayj\"aq",
        "i<lt>a<gt><esc>\nzz<a>\n",
    );
}

#[test]
fn test_795_two_yanked_values_do_not_run() {
    assert_keys("xd\nxd\nabc\n", "Cvl\"ayjj,\"aq", "xd\nxd\nabc\n");
}

#[test]
fn test_795_surround_replace_of_a_missing_pair_keeps_later_keys() {
    assert_keys("(ab)\ncd\nef\ngh\n", "Qmr({xdQq", "ef\ngh\n");
}
