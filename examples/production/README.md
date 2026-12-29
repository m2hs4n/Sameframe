# Sameframe as a product (production mode)

In production mode, the default, Sameframe is a site you can put online and sell access to:
anyone can create an account, try a demo room, and buy one of **your** plans. This example
runs it behind Caddy with automatic HTTPS. The private (invite-only) mode is a setting,
`SAMEFRAME_MODE=private`; nothing here is needed for it.

```sh
# from this directory
cp .env.example .env            # set SAMEFRAME_DOMAIN
docker compose up -d
docker compose logs sameframe | grep -A3 "first admin"   # the generated admin password
```

Requirements: a DNS `A`/`AAAA` record for the domain pointing at this host, and ports 80
and 443 reachable from the internet.

## Set up the shop

Sign in as `admin`. **Admin → Overview** shows a checklist; it is done when every line is
ticked:

1. **Plans** — Admin → Plans → New plan. A plan is a price, a period and what it includes:

   | Field | Meaning |
   |---|---|
   | Price, currency, period | What one purchase costs and how many days it lasts. Price 0 makes a free plan people can start themselves; period 0 never expires. |
   | Storage | Space for uploads and downloads. "No storage" is a streaming-only plan: YouTube and links, no files. |
   | People per room | How many can be in one of the buyer's rooms at once, the buyer included. |
   | Rooms | How many rooms the buyer can own. |
   | Downloads | The server fetches a video from a link into the buyer's library (uses their storage). |
   | Calls | Voice and video in the buyer's rooms. |
   | Public link | Friends join the buyer's rooms without an account. |

   A typical set: a free plan (streaming only, 2 people, 1 room), a small paid plan
   (2 GB, 5 people) and a larger one (20 GB, 15 people, downloads, public link).

2. **How people pay** — Admin → Site.
   - *Manual payments* (on by default): write the instructions buyers see — a bank
     account, a payment link, a wallet address, "message me on …". A buyer places an order,
     pays you outside Sameframe and can type a reference; you confirm it under
     Admin → Orders → **Mark paid**, and their plan starts.
   - *Codes*: Admin → Codes generates voucher codes for a plan. Sell them wherever you
     like (your own shop, a marketplace, by hand); the buyer types the code under
     Plans → "Have a code?" and the plan starts at once. Works in every country and with
     any payment method.
   - *Stripe* (optional): see below.

3. **Demo** — Admin → Site → Demo. Paste a link (YouTube, a direct video link, HLS) or
   choose a file from your own library. Every account can then open a demo room with that
   one film and invite a friend to see the sync before buying.

4. **Terms and privacy** — Admin → Site. Plain text; the pages appear in the footer and on
   the sign-up form once they are written. You are the seller: these texts, taxes and
   refunds are yours to get right.

5. **Name and texts** — Admin → Site: the site name (replaces "Sameframe" in the header
   and titles), the headline and paragraph of the landing page, a contact line.

## What buyers get

- A landing page at `/` with your plans, a sign-up form, and a **Plans** page where they
  see their plan, storage and orders.
- Their **own private library**: nobody else, other subscribers included, can list or open
  their files. A file is only streamed to people who are in a room playing it.
- **Seats**: a room holds as many people as the owner's plan says. Friends need a free
  account, or nothing at all when the owner switches on the room's public link.
- When a plan ends, the buyer's rooms pause and their files stay. Nothing is deleted;
  buying a plan again brings everything back.

Every purchase buys one period. Nothing renews or charges by itself.

## Stripe

1. In the Stripe dashboard create a **webhook endpoint** for
   `https://<your domain>/api/billing/stripe/webhook` with the events
   `checkout.session.completed`, `checkout.session.async_payment_succeeded`,
   `checkout.session.async_payment_failed` and `checkout.session.expired`.
2. Put the secret key (`sk_…`) and the endpoint's signing secret (`whsec_…`) into `.env`
   and run `docker compose up -d`.
3. Plans with a price now show a card button. A plan's price must be in the currency's
   smallest unit as Stripe counts it (cents for USD and EUR; whole units for JPY); the
   plan editor does the conversion for ordinary currencies. Mind Stripe's minimum charge.

**Test before you sell.** The Stripe integration was written from Stripe's documentation
and tested against a stand-in, not against Stripe itself. Use test keys (`sk_test_…`) and
a test card first and check that the order turns to "paid" under Admin → Orders.

If a payment arrives for an order that was cancelled in the meantime, Sameframe does not
guess: it writes a warning to the log (`docker compose logs sameframe | grep -i stripe`)
and you either refund it in Stripe or grant the plan under Admin → Users → Set plan.

## Running it responsibly

- **Backups.** Everything is in the `sameframe-data` volume: one SQLite database
  (`sameframe.db`: accounts, plans, orders, codes) and the media. Follow
  [Backup and restore](../../docs/DEPLOYMENT.md#backup-and-restore) and schedule it; the
  order history is your books.
- **Disk.** The storage you sell must exist. Admin → Overview shows used and free space;
  `SAMEFRAME_MIN_FREE_MB` keeps a reserve so the database never runs out of room.
- **Downloads make your server fetch URLs for strangers.** Private and loopback addresses
  are refused, but the check cannot see every redirect. Keep the Sameframe container on a
  network of its own, as this compose file does, and include *Downloads* only in plans you
  are comfortable with.
- **Passwords.** Production mode requires 8 characters by default
  (`SAMEFRAME_PASSWORD_MIN_LENGTH`). There is no "forgot password" e-mail yet: a user who
  is locked out writes to you, and you set a new password under Admin → Users.
- **Abuse.** Sign-up is limited to 5 accounts per address per hour, and you can close
  sign-up under Admin → Site at any time. Disable or delete accounts under Admin → Users.
- **Calls** need HTTPS (you have it here) and, for people behind strict networks, a TURN
  relay: [examples/turn](../turn/README.md).
- **Why SQLite and not PostgreSQL?** Sameframe is one process by design, so a database
  server would add a service to run without adding capacity. SQLite carries thousands of
  accounts for this workload and backs up as one file.

The full specification of this mode is [docs/PRODUCTION.md](../../docs/PRODUCTION.md).
