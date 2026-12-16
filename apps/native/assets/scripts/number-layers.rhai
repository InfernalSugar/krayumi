// menu: Number the layers
// Krayumi's sample script: puts a number in front of each layer's name, top first.
//
// A script reads the project and asks for changes; Krayumi makes them when it has
// finished, all as one step (Undo takes them back). What a script can use:
//
//   layers()                 each layer, top first: .id, .name, .opacity (0-100), .visible
//   active_layer()           the id of the layer you're on
//   frame(), frames()        the frame on show (from 1) and how many there are
//   rename_layer(id, name)   set_opacity(id, 0-100)   show_layer(id, true or false)
//   go_to_frame(n)           act("Extend frame")  (any of the app's actions, by name)
//   print("…")               shown when the script has finished
let n = 1;
for l in layers() {
    rename_layer(l.id, `${n}. ${l.name}`);
    n += 1;
}
print(`Numbered ${n - 1} layers.`);
