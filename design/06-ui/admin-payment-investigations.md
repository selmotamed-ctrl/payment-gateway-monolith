# Admin payment investigation plan · 2026-12-28

## Audit and decisions

An operator often starts with one reference and no merchant name. Applications currently owns the only link list. Its search checks the key alone. An attempt reference identifies a particular charge, while one reusable link can have many attempts. Preserve this distinction in the drawer and in results.

1. Add Payment links beside Payment attempts. Resolve a complete payment reference to its link, retaining key search and wallet filters. Use exact IDs on reload. Show merchant, application, amount, usage, expiry and state before technical identifiers. Show the link’s paged attempts including unsuccessful retries. Make the return path from an attempt explicit.
2. Give attempts a stable address. Follow the merchant payment page’s summary-first hierarchy. Keep the admin breakdown, restricted values, provider steps, callbacks, retries and governed actions. Use the same route from statements, merchant history and inbound messages. Move inbound webhooks to a separate diagnostic list. Preserve old bookmarks.
3. Replace competing wallet actions with one details destination. Keep identity and balance on overview. Move shards to GL account, retain checkpoint controls for finance users and paginate the snapshot with totals computed over all rows. Keep statement, assigned applications, cash-outs and status history separate. Link the payment-link count to the wallet scope.
4. Journal entries also lack durable addresses. Reuse the balanced posting view and make both directions of statement → journal → attempt navigable. Keep the originating list in browser history.
5. Additional findings include application profiles and individual inbound events in nested panels, and cash-out and dispute reviews mixing decisions with inspection. Prioritize durable read views along the payment trail. Preserve decision forms and contextual diagnostics with their existing permissions. Avoid exposing callback payloads on summary screens.

## Delivery and acceptance

Use existing core authorization and response shapes. Mirror routes in Sandbox, map help and translate labels. Validate a key, a full reference, a reusable link, unknown IDs, redacted money, no attempts and page boundaries. Check refresh, browser Back, legacy query links, narrow layouts and Arabic. Run focused model and database tests, design generation, UI checks and the repository gates. Verify locally after the deployment prerequisites pass.

## Additional navigation found during implementation

Global search sent attempts to merchant history and required a merchant ID. Route hits directly to the payment. An exact reference search in Payment links should offer the matching attempt beside its link, even when hundreds of later attempts exist. Give application profiles and individual webhook events their own addresses. Route journal references from adjustments, disputes, GL lines and cash-outs to the same posting page. Keep their governed review forms in place.
