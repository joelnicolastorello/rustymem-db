# 0011 Team-signed builds and automatic secret moves on macOS

Superseded by decision 0024: builds are signed ad hoc again and the old build hands its secrets over.

Decision 0009 moves the keychain secrets by hand after every new build, because an ad-hoc signed
binary is known to the keychain only by its code hash. A binary signed with an Apple Development
identity carries a team identifier instead. Tested on 2026-12-17 with throwaway secrets: between
two builds of different code hash signed by the same team and installed by a rename at the same
path, the new build reads and deletes the secrets of the old one without a prompt. Xcode creates
that identity for any Apple account, a free one included.

The tests also showed that a build of another identity cannot read the old secrets but can delete
them, while the old build sometimes cannot delete its own item once the file that stored it was
replaced ("Invalid attempt to change the owner of this item"). So a move reads with the old
binary, deletes with the new one (the old one only as a fallback) and stores with the new one.

`scripts/install-local-macos.sh` builds, signs with the first Apple Development identity (or
`RUSTYMEM_SIGN_IDENTITY`), installs by a rename, keeps the replaced binary and runs the move;
`rekey-keychain-macos.sh` does nothing between builds of the same team. Release binaries stay
ad-hoc signed, so `install.sh` also installs by a rename, keeps the binary it replaces and runs
the move with the script that the macOS archives now include. Decision 0009 still describes the
rest of one move.
