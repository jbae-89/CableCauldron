# dev_cablecauldron

Working folder for CableCauldron, a SolidCraft 0.50 plugin for jacketed cables.

- `src/cablecauldron/`: the current source (build: `nix develop -c ./build.sh`; tests on the
  real engine: `tools/hosttest.sh`). Its README and CHANGELOG say the rest.
- `releases/`: each version's plugin package (`cablecauldron-X.Y.Z.zip`, to install in
  SolidCraft) and its source (`-src.zip`).
- `old_versions/`: source zips from before this folder (0.7.0 from the claude.ai chat).
