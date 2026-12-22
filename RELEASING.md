# Releasing

1. Set the version in `Cargo.toml`, merge to `main`.
2. Tag what GitHub has, not what your copy has: `git fetch origin; git tag vX.Y.Z origin/main; git push origin vX.Y.Z`.
3. The store list is `addons.json` on `main` of **gelenmedya/rustyfiles**. Branch from there, update rustyisland's version,
   url, sha256 and size from the release's `release-info.txt`, and open a pull request into gelenmedya/rustyfiles.

Do not point `RUSTYFILES_ADDONS_MANIFEST` at a personal branch: that PC then sees releases nobody else gets.
