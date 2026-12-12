# `wal-fetch`

`restore_command` helper for the pg-native backup repository. PostgreSQL calls it once per WAL
segment during recovery:

```conf
restore_command = 'wal-fetch s3://pg-backups/prod/wal %f %p'
```

The positional contract is the same one the design fixed for P9-T03:

```text
wal-fetch <target> <file> <destination>
```

`<file>` is PostgreSQL `%f` (a WAL segment, `.partial`, `.history` or `.backup` label) and
`<destination>` is `%p`. `--destination <path>` is accepted as an alternative to the third
positional. Only a plain file name is accepted for `%f`; a slash, `..`, a leading dot or an
absolute path is refused before any filesystem or network access.

The segment is written to a temporary sibling, `fsync`ed and atomically renamed, so `%p` never
appears half-written. The one-line success diagnostic carries the SHA-256 so an operator can match
it against the backup manifest. Standard output stays empty (PostgreSQL ignores it); diagnostics go
to stderr.

## Targets

| Target | Behaviour |
| :--- | :--- |
| `/path`, `file:///path` | local directory; reads `<target>/<file>` |
| `s3://bucket/prefix` | S3/MinIO object `<prefix>/<file>` over AWS Signature Version 4 |
| anything else | `UNSUPPORTED_TARGET`, exit 3 |

`file://localhost/path` is also accepted; another authority is unsupported. A malformed `s3://`
URL is a configuration error (exit 2).

## S3 / MinIO

SigV4 is computed in process with the workspace `hmac`/`sha2` crates. `curl` only performs the
TLS/HTTP exchange; the `Authorization`, `x-amz-date`, `x-amz-content-sha256` and (when present)
`x-amz-security-token` headers are handed to it over stdin, never on `argv`. Redirects are refused
(`--max-redirs 0`), the protocol is pinned (`--proto =https` or `=http`), and the request has a
bounded timeout and a bounded retry count.

The endpoint and credentials use the daemon's keys:

| Variable | Default | Notes |
| :--- | :--- | :--- |
| `BACKUP_PRIMARY_S3_ENDPOINT` | `https://s3.<region>.amazonaws.com` | `http` is allowed for a loopback MinIO; an optional base path is supported |
| `BACKUP_PRIMARY_S3_ACCESS_KEY` | — (required) | access key id |
| `BACKUP_PRIMARY_S3_SECRET_KEY` | — (required) | secret; never logged, never on `argv` |
| `BACKUP_PRIMARY_S3_REGION` | `us-east-1` | SigV4 region |
| `S3_SESSION_TOKEN` / `AWS_SESSION_TOKEN` | — | temporary session token; `S3_SESSION_TOKEN` wins, as in Bun's S3 client |
| `WAL_FETCH_S3_ADDRESSING_STYLE` | `path` | `path` (the daemon's style) or `virtual` |
| `WAL_FETCH_S3_TIMEOUT_MS` | `BACKUP_COMMAND_TIMEOUT_MS` (30 min) | per attempt, clamped to 50 ms .. 1 h |
| `WAL_FETCH_S3_ATTEMPTS` | `3` | total attempts, clamped to 1 .. 10; retries transport errors, 408, 429 and 5xx |
| `WAL_FETCH_S3_RETRY_DELAY_MS` | `200` | base delay, multiplied by the attempt number |

For a local MinIO:

```bash
export BACKUP_PRIMARY_S3_ENDPOINT=http://127.0.0.1:9000
export BACKUP_PRIMARY_S3_ACCESS_KEY=...
export BACKUP_PRIMARY_S3_SECRET_KEY=...
wal-fetch s3://pg-backups/prod/wal 000000010000000000000001 /var/lib/postgresql/18/main/pg_wal/000000010000000000000001
```

In production, put the credentials in a root/postgres-readable `EnvironmentFile=` for the
PostgreSQL unit (or a wrapper script), not in `postgresql.conf`. `curl` uses the system CA store;
set `CURL_CA_BUNDLE` for a private CA rather than disabling verification.

## Exit codes

| Code | Meaning |
| :--- | :--- |
| `0` | segment fetched and atomically written |
| `1` | local segment missing, unsafe name, or local IO error (PostgreSQL treats it as end-of-archive) |
| `2` | configuration error: bad target URL, missing S3 keys, invalid timeout, `curl` absent |
| `3` | unsupported target, or the S3 object does not exist (`404`) |
| `4` | S3 transport/TLS/authentication/HTTP failure after retries |

Every non-zero code makes PostgreSQL ask for another segment; the distinction is for the operator
and for tests. A failed S3 fetch never leaves a partial destination file.

## Scope

This helper fetches a **raw** object at `<prefix>/<file>`. The pg-native daemon stores WAL as the
encrypted envelope `wal/<target>/<file>.zst.enc`; that layout (and the `.partial` spool fallback)
is restored by `backup-daemon-rs wal-fetch <target> %f %p`, which reads every configured tier and
decrypts with `BACKUP_ENCRYPTION_KEY_HEX`. Use this binary when the archive exposes the WAL file
itself (for example an operator-exported bucket or a raw local repository).

## Tests

In-file unit tests cover target/URL parsing, endpoint and environment validation, the SigV4
known-answer signature (including the session-token signed headers), path vs virtual-host URLs,
percent encoding, exit-code mapping, and a `std::net::TcpListener` fake S3 server for `200`, `403`,
`404`, timeout and retry cases. No external network is used; the fake server binds `127.0.0.1:0`.
