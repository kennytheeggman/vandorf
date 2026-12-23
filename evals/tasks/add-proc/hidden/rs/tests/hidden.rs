use shop::app::{run_checkout, types::*};

fn item(price: i64, count: i64) -> Item {
    Item { name: "x".into(), price, count }
}

#[test]
fn checks_out() {
    let of = |items: &[Item], coupon: &str| run_checkout(items.to_vec().into(), coupon.into()).unwrap();
    assert!(matches!(of(&[], ""), Receipt::Empty));
    assert!(matches!(of(&[], "NOPE"), Receipt::Empty));
    assert!(matches!(of(&[item(100, 2), item(50, 1)], ""), Receipt::Priced(749)));
    assert!(matches!(of(&[item(5000, 1)], ""), Receipt::Priced(5000)));
    assert!(matches!(of(&[item(5000, 1)], "TEN"), Receipt::Priced(4999)));
    assert!(matches!(of(&[item(10, 1)], "THIRD"), Receipt::Priced(506)));
    assert!(matches!(of(&[item(10, 1)], "NOPE"), Receipt::BadCoupon(c) if &*c == "NOPE"));
}
