# Security policy

Report vulnerabilities privately through GitHub's "Report a vulnerability" button, not in public issues. Only the latest release receives fixes.

## Model

```mermaid
flowchart LR
  R[Request] --> H{Loopback bind: local Host?} -->|no| X[403]
  H -->|yes| P{API or metrics with token set?}
  P -->|bad token| U[401]
  P -->|ok| S[Response with CSP and no-store]
```

- Binds to loopback by default; a non-loopback bind without a token is refused unless `--allow-insecure`.
- Without a token, any local user on the machine can read the data, including process and user names.
- No TLS: use an SSH tunnel or a reverse proxy. A proxy in front of a loopback bind must send `Host: localhost`.
- There is no rate limiting of token attempts; use a long random token.
- The web API is read-only.
