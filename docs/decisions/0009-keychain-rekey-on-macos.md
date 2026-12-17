# 0009 Moving keychain secrets to a new build on macOS

macOS ties each keychain item to the code hash of the binary that created it, and locally built
or ad-hoc signed binaries have no other identity, so every new version would ask for the login
password once per secret. For a user who works with a screen reader those dialogs are a barrier.
`scripts/rekey-keychain-macos.sh` reads each secret with the old binary, deletes its item, stores
it with the new binary and checks it, one secret at a time, putting it back on failure and
recording progress so it can be run again. A stable self-signed identity would not help: without
an Apple team identifier the keychain still partitions items by code hash.
