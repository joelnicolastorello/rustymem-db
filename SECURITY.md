# Security policy

## Reporting a vulnerability

Report it privately through GitHub:
https://github.com/joelnicolastorello/rustymem-db/security/advisories/new (the repository's
Security tab, then "Report a vulnerability"). Do not open a public issue, and do not put real
secrets in the report.

Say what an attacker can do, on which system, and how to reproduce it with throwaway data (a
database made with `--db`, a test credential). One maintainer answers reports as time allows.

## Supported versions

Only the latest release gets fixes.

## What rustymem-db protects

The README's [Security model](README.md#security-model) says what is in scope: secrets stay out of
the database, exports and backups; every secret handed out passes an approval (on by default from
0.5.0) and is logged. It also says what is not: a program that already runs as you, and an
assistant that follows instructions hidden in pages or files it reads.
