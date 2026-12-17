// Krayumi's sample action plugin: every layer shown, at full strength.
//
// An action plugin is a script (the same safe commands as File › Scripts) packed as a
// plugin: it asks for its permissions and is off until you switch it on.
let n = 0;
for l in layers() {
    if !l.visible || l.opacity < 100 {
        show_layer(l.id, true);
        set_opacity(l.id, 100);
        n += 1;
    }
}
print(`Showed ${n} layers at full strength.`);
