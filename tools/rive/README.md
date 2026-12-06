# Checking Krayumi's Rive export in Rive's own runtime

The Rive export (`apps/native/src/shell/engine/rive.rs`) writes Rive's binary runtime
format. To confirm a file opens in Rive's web runtime:

```sh
mkdir -p /tmp/rive-check && cp tools/rive/check.mjs /tmp/rive-check/
(cd /tmp/rive-check && npm install --ignore-scripts @rive-app/canvas-advanced)
KRAYUMI_RIVE_CHECK=/tmp/rive-check cargo test -p krayumi-native rives_runtime_reads_it -- --ignored --nocapture
```

The test writes a small animation, opens it with `@rive-app/canvas-advanced` (no canvas
needed) and checks the artboard, the animation, and a layer's node after its last key.
