This project prices a shop's orders. Add checking out to it: a top-level proc

    proc Checkout(items: []Item, coupon: string): Receipt

with `type Receipt = enum { Empty, BadCoupon(string), Priced(int) }`:

- `Empty()` if there are no items (whatever the coupon);
- the total is each item's price times its count, summed;
- a coupon of `""` means none. Otherwise look it up with the project's
  coupons: an unknown one gives `BadCoupon` with its code, a known one takes that
  many percent off the total, rounding the discount down;
- an order of 5000 or more after the discount ships free; below that, 499 is
  added;
- `Priced` has what's to pay.

Put it in `sys/checkout.sys`, and test it.
