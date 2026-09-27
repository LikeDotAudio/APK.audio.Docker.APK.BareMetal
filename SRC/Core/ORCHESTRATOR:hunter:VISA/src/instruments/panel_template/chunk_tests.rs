// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `chunk.rs` — chunking splits banks and "all" means one group.

use super::*;
use serde_json::json;

#[test]
fn chunking_splits_banks_and_all_means_one_group() {
    let items = vec![1, 2, 3, 4, 5];
    assert_eq!(chunk(&items, &json!("all")), vec![vec![1, 2, 3, 4, 5]]);
    assert_eq!(chunk(&items, &json!(2)), vec![vec![1, 2], vec![3, 4], vec![5]]);
    let empty: Vec<i32> = vec![];
    assert!(chunk(&empty, &json!("all")).is_empty());
}
