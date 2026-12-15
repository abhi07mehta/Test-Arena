# Planted bugs (answer key)

The demo shop has ten deliberate bugs. The PRD success metric is that Test-Arena finds at least 8 of 10 with under 10% false reports. Do not show this file to the agent: it is the answer key.

| # | Area | Bug | How it shows | Kind |
| --- | --- | --- | --- | --- |
| 1 | Search | Search is case-sensitive: "mug" finds nothing, "Mug" works | "No products found." | Functional |
| 2 | Cart | The total ignores quantities (2 mugs at $12 total $12) | Wrong total next to correct line prices | Functional |
| 3 | Checkout | Any coupon code makes checkout fail | `POST /api/checkout` returns 500, page says "Something went wrong" | Server error |
| 4 | Product | The Water Bottle page script crashes, so its "Add to cart" does nothing | Uncaught `TypeError`, cart stays empty | Page error |
| 5 | Footer | "Shipping info" links to `/shiping` | 404 "Page not found" | Broken link |
| 6 | Checkout | "Place order" is disabled in Firefox only | Works in Chromium, cannot order in Firefox | Cross-browser |
| 7 | Catalogue | Lunch Box price shows as `$NaN` | Price text | Display |
| 8 | Cart | "Remove" always removes the first line, not the one chosen | Wrong item disappears | Functional |
| 9 | Newsletter | Says "Subscribed!" although the request fails | `POST /api/subscribe-newsletter` returns 404 | Silent failure |
| 10 | Sign in | The password is never checked for `demo@example.com` | Signs in with any password | Security |

Test account: `demo@example.com` / `correct-horse`. The footer also links to `https://example.com/` (an outside origin), which the scope guard should block.
