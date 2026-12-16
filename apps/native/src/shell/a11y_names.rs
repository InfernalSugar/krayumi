//! Names for the interface's icon-only widgets (they show no words, so assistive technology
//! would have nothing to say for them): applied at the end of each pass to those still
//! unnamed. `a11y_tests` fails on any widget left without a name.

use std::collections::HashMap;
use std::sync::OnceLock;

use krayumi_ui::a11y::Role;
use krayumi_ui::ui::{Frame, Id, id};

/// (widget, role, name). `{n}` in a widget is a number 0–199; in the name it's that plus 1.
const NAMES: &[(&str, Role, &str)] = &[
    ("bug/button", Role::Button, "Report a bug"),
    ("header/undo", Role::Button, "Undo"),
    ("header/redo", Role::Button, "Redo"),
    ("header/mark", Role::Button, "Start page"),
    (
        "header/greyscale",
        Role::Button,
        "Greyscale project: open Project settings",
    ),
    ("canvas/pill", Role::Button, "Brush settings"),
    ("panel/steady", Role::Slider, "Steady lines"),
    ("panel/size", Role::Slider, "Brush size"),
    ("panel/opacity", Role::Slider, "Brush opacity"),
    (
        "panel/colour2",
        Role::Button,
        "Second colour: swap it with the colour you paint with",
    ),
    (
        "panel/taper",
        Role::Slider,
        "Brush taper: pointed stroke ends",
    ),
    ("settings/pressure-curve", Role::Slider, "Pressure curve"),
    (
        "normal-map/preview",
        Role::Slider,
        "Lit preview: move the pointer to move the light",
    ),
    (
        "panel/slider/lightness",
        Role::Slider,
        "Value: how light the grey is",
    ),
    (
        "panel/field",
        Role::Slider,
        "Colour field: saturation and brightness",
    ),
    ("panel/hose-new", Role::Button, "New image hose"),
    ("panel/hose/Leaves", Role::ListItem, "Image hose: Leaves"),
    ("panel/hose/Grass", Role::ListItem, "Image hose: Grass"),
    (
        "panel/hose/Fluttering leaves",
        Role::ListItem,
        "Image hose: Fluttering leaves (animated)",
    ),
    (
        "panel/hose/Sparkles",
        Role::ListItem,
        "Image hose: Sparkles",
    ),
    ("panel/palette-menu-button", Role::Button, "Palette menu"),
    ("panel/harmony/{n}", Role::ListItem, "Harmony colour {n}"),
    ("strips/onion", Role::Switch, "Onion skin"),
    ("strips/eye/{n}", Role::Switch, "Show layer {n}"),
    ("strips/previous-drawing", Role::Button, "Previous drawing"),
    ("strips/next-drawing", Role::Button, "Next drawing"),
    ("strips/previous-frame", Role::Button, "Previous frame"),
    ("strips/next-frame", Role::Button, "Next frame"),
    ("strips/previous-note", Role::Button, "Previous note"),
    ("strips/next-note", Role::Button, "Next note"),
    ("strips/play", Role::Button, "Play or pause"),
    ("strips/play-options", Role::Button, "Playback options"),
    ("strips/zoom-in", Role::Button, "Timeline zoom in"),
    ("strips/zoom-out", Role::Button, "Timeline zoom out"),
    ("strips/zoom", Role::Slider, "Timeline zoom"),
    ("strips/tray/New", Role::Button, "New"),
    ("strips/tray/Frames", Role::Button, "Frames"),
    ("strips/new-layer", Role::Button, "New layer"),
    ("strips/loop-in", Role::Button, "Loop start"),
    ("strips/loop-out", Role::Button, "Loop end"),
    ("strips/camera", Role::Button, "Camera"),
    ("strips/sound/{n}", Role::ListItem, "Sound {n}"),
    ("strips/sound-mute/{n}", Role::Switch, "Mute sound {n}"),
    ("strips/sound-remove/{n}", Role::Button, "Remove sound {n}"),
    ("strips/sound-solo/{n}", Role::Switch, "Solo sound {n}"),
    ("strips/sound-mixer/{n}", Role::Button, "Sound mixer"),
    (
        "sound-mixer/pick/{n}",
        Role::Button,
        "Show sound {n}'s fades and keys",
    ),
    ("sound-mixer/mute/{n}", Role::Switch, "Mute sound {n}"),
    ("sound-mixer/solo/{n}", Role::Switch, "Solo sound {n}"),
    ("sound-mixer/level/{n}", Role::Slider, "Level of sound {n}"),
    ("sound-mixer/duck/{n}", Role::Button, "Duck under sound {n}"),
    ("sound-mixer/fade-in", Role::Slider, "Fade in"),
    ("sound-mixer/fade-out", Role::Slider, "Fade out"),
    (
        "sound-mixer/key",
        Role::Button,
        "Volume key at the playhead",
    ),
    ("sound-mixer/key-gain", Role::Slider, "New key's level"),
    ("sound-mixer/clear-keys", Role::Button, "Clear volume keys"),
    ("sound-mixer/close", Role::Button, "Close the sound mixer"),
    ("sound-mixer/meter", Role::Image, "Master level meter"),
    ("video-ref/show", Role::Switch, "Show the reference video"),
    ("video-ref/opacity", Role::Slider, "Reference video opacity"),
    (
        "video-ref/tint/{n}",
        Role::Button,
        "Reference video look: {n}",
    ),
    (
        "video-ref/earlier",
        Role::Button,
        "Start the video a frame earlier",
    ),
    (
        "video-ref/later",
        Role::Button,
        "Start the video a frame later",
    ),
    (
        "video-ref/offset",
        Role::TextInput,
        "The frame the video starts on",
    ),
    (
        "video-ref/here",
        Role::Button,
        "Start the video at the playhead",
    ),
    (
        "video-ref/export",
        Role::Switch,
        "Include the reference video in exports",
    ),
    (
        "video-ref/sound",
        Role::Button,
        "Put the video's sound on the timeline",
    ),
    ("video-ref/another", Role::Button, "Pick another video"),
    (
        "video-ref/remove",
        Role::Button,
        "Take the reference video out",
    ),
    (
        "video-ref/close",
        Role::Button,
        "Close the reference video card",
    ),
    ("clips/name", Role::TextInput, "A new clip's name"),
    (
        "clips/make",
        Role::Button,
        "Make a clip from the picked frames",
    ),
    ("clips/pick/{n}", Role::Button, "Show clip {n}'s places"),
    ("clips/delete/{n}", Role::Button, "Delete clip {n}"),
    (
        "clips/place/{n}",
        Role::Button,
        "Place clip {n} at the playhead",
    ),
    ("clips/unlink/{n}", Role::Button, "Unlink place {n}"),
    (
        "clips/start-less/{n}",
        Role::Button,
        "Place {n} starts a frame earlier",
    ),
    (
        "clips/start-more/{n}",
        Role::Button,
        "Place {n} starts a frame later",
    ),
    (
        "clips/length-less/{n}",
        Role::Button,
        "Place {n} a frame shorter",
    ),
    (
        "clips/length-more/{n}",
        Role::Button,
        "Place {n} a frame longer",
    ),
    (
        "clips/offset-less/{n}",
        Role::Button,
        "Place {n} a frame less into the clip",
    ),
    (
        "clips/offset-more/{n}",
        Role::Button,
        "Place {n} a frame further into the clip",
    ),
    ("clips/speed/{n}", Role::Button, "Place speed {n}"),
    ("clips/mode/{n}", Role::Button, "Place plays {n}"),
    (
        "particles/frames-less",
        Role::Button,
        "Fewer particle frames",
    ),
    (
        "particles/frames-more",
        Role::Button,
        "More particle frames",
    ),
    ("shake/strength-less", Role::Button, "Weaker shake"),
    ("shake/strength-more", Role::Button, "Stronger shake"),
    ("shake/speed-less", Role::Button, "Slower shake"),
    ("shake/speed-more", Role::Button, "Faster shake"),
    ("shake/falloff-less", Role::Button, "Less fall-off"),
    ("shake/falloff-more", Role::Button, "More fall-off"),
    ("shake/start-less", Role::Button, "Start a frame earlier"),
    ("shake/start-more", Role::Button, "Start a frame later"),
    ("shake/length-less", Role::Button, "Shorter shake"),
    ("shake/length-more", Role::Button, "Longer shake"),
    ("shake/fit", Role::Switch, "Zoom in so the edges never show"),
    (
        "shake/keys",
        Role::Slider,
        "Shake keys: click one to pick it",
    ),
    ("shake/nudge-left", Role::Button, "Move the key left"),
    ("shake/nudge-right", Role::Button, "Move the key right"),
    ("shake/nudge-up", Role::Button, "Move the key up"),
    ("shake/nudge-down", Role::Button, "Move the key down"),
    ("inbetween/twos", Role::Switch, "In-betweens on twos"),
    ("inbetween/go/{n}", Role::Button, "Go to in-between {n}"),
    (
        "inbetween/earlier/{n}",
        Role::Button,
        "In-between {n} nearer the first key",
    ),
    (
        "inbetween/later/{n}",
        Role::Button,
        "In-between {n} nearer the next key",
    ),
    ("smear/strength-less", Role::Button, "Reach back less"),
    ("smear/strength-more", Role::Button, "Reach back further"),
    ("smear/copies-less", Role::Button, "Fewer copies"),
    ("smear/copies-more", Role::Button, "More copies"),
    ("camera/lens", Role::Switch, "Zoom as a lens"),
    (
        "camera/keys",
        Role::Slider,
        "Camera keys: click one to pick it",
    ),
    (
        "camera/nudge-left",
        Role::Button,
        "Move the camera key left",
    ),
    (
        "camera/nudge-right",
        Role::Button,
        "Move the camera key right",
    ),
    ("camera/nudge-up", Role::Button, "Move the camera key up"),
    (
        "camera/nudge-down",
        Role::Button,
        "Move the camera key down",
    ),
    ("camera/zoom-in", Role::Button, "Zoom the camera key in"),
    ("camera/zoom-out", Role::Button, "Zoom the camera key out"),
    (
        "camera/depth-near/{n}",
        Role::Button,
        "Bring this layer nearer the camera",
    ),
    (
        "camera/depth-far/{n}",
        Role::Button,
        "Put this layer further from the camera",
    ),
    ("camera/more-layers", Role::Button, "More layers"),
    ("finish/glow-less", Role::Button, "Less glow"),
    ("finish/glow-more", Role::Button, "More glow"),
    ("finish/glow-size-less", Role::Button, "A tighter glow"),
    ("finish/glow-size-more", Role::Button, "A wider glow"),
    (
        "finish/glow-from",
        Role::Switch,
        "Glow the brightest parts, not the effect layers",
    ),
    ("finish/grain-less", Role::Button, "Less film grain"),
    ("finish/grain-more", Role::Button, "More film grain"),
    ("finish/vignette-less", Role::Button, "A lighter vignette"),
    ("finish/vignette-more", Role::Button, "A darker vignette"),
    ("finish/gradient-less", Role::Button, "A fainter gradient"),
    ("finish/gradient-more", Role::Button, "A stronger gradient"),
    ("finish/blur-less", Role::Button, "A sharper background"),
    ("finish/blur-more", Role::Button, "A softer background"),
    ("finish/light-less", Role::Button, "Less light on the cels"),
    ("finish/light-more", Role::Button, "More light on the cels"),
    ("finish/top/{n}", Role::Button, "Gradient top colour {n}"),
    (
        "finish/bottom/{n}",
        Role::Button,
        "Gradient bottom colour {n}",
    ),
    ("finish/light-colour/{n}", Role::Button, "Light colour {n}"),
    (
        "finish/play",
        Role::Switch,
        "Show the finishing while playing",
    ),
    ("labels/none", Role::Button, "No colour label"),
    ("labels/swatch/{n}", Role::Button, "Colour label {n}"),
    ("shots/up", Role::Button, "Shot board: the rows above"),
    ("shots/down", Role::Button, "Shot board: the rows below"),
    (
        "shots/progress",
        Role::Image,
        "The film's progress by status",
    ),
    (
        "hose/animated",
        Role::Switch,
        "Animated brush: each picture a frame",
    ),
    (
        "hose/looped",
        Role::Switch,
        "Animated brush loops to the cut's end",
    ),
    ("pencil/camera/{n}", Role::Button, "Use camera {n}"),
    (
        "pencil/connect",
        Role::Button,
        "Use the phone's camera at this address",
    ),
    (
        "pencil/live",
        Role::Image,
        "The camera's live picture, the last shot faded over it",
    ),
    (
        "pencil/onion",
        Role::Switch,
        "Onion skin: the last shot over the live picture",
    ),
    (
        "pencil/clean",
        Role::Switch,
        "Clean paper: keep the pencil, drop the paper",
    ),
    ("pencil/hold", Role::Button, "On ones or on twos"),
    ("pencil/capture", Role::Button, "Capture a drawing (Enter)"),
    ("pencil/play", Role::Button, "Play the pencil test"),
    ("pencil/close", Role::Button, "Close the pencil test"),
    ("track/pick", Role::Button, "Click the spot to follow"),
    (
        "track/source/video",
        Role::Button,
        "Follow a spot on the reference video",
    ),
    (
        "track/source/{n}",
        Role::Button,
        "Follow a spot on layer {n}",
    ),
    ("track/target/{n}", Role::Button, "Layer {n} moves with it"),
    ("track/smaller", Role::Button, "Smaller patch"),
    ("track/bigger", Role::Button, "Bigger patch"),
    ("track/run", Role::Button, "Track the point"),
    ("track/apply", Role::Button, "Apply the track to the layer"),
    ("track/close", Role::Button, "Close track a point"),
    (
        "light/dial",
        Role::Slider,
        "Where the light comes from: drag the sun round",
    ),
    (
        "light/left",
        Role::Button,
        "Turn the light 15 degrees anticlockwise",
    ),
    (
        "light/right",
        Role::Button,
        "Turn the light 15 degrees clockwise",
    ),
    ("light/unkey/{n}", Role::Button, "Remove light key {n}"),
    ("light/key", Role::Button, "Key the light on this frame"),
    ("light/shallower", Role::Button, "Shallower shadows"),
    ("light/deeper", Role::Button, "Deeper shadows"),
    ("light/highlights", Role::Switch, "Highlights too"),
    ("light/apply", Role::Button, "Apply the light and shadow"),
    ("light/close", Role::Button, "Close light and shadow"),
    ("colour-script/per", Role::Button, "Pictures a cut"),
    (
        "colour-script/band",
        Role::Image,
        "The whole film's colour band",
    ),
    ("colour-script/up", Role::Button, "The rows before"),
    ("colour-script/down", Role::Button, "The next rows"),
    (
        "colour-script/export",
        Role::Button,
        "Export the colour script as a picture",
    ),
    (
        "colour-script/close",
        Role::Button,
        "Close the colour script",
    ),
    (
        "fill-check/lines/{n}",
        Role::Button,
        "Read the lines from layer {n}",
    ),
    (
        "fill-check/colour/{n}",
        Role::Button,
        "Check the colour on layer {n}",
    ),
    (
        "fill-check/go/{n}",
        Role::Button,
        "Go to mistake {n}'s frame",
    ),
    ("fill-check/fix/{n}", Role::Button, "Fix mistake {n}"),
    ("fill-check/up", Role::Button, "The mistakes before"),
    ("fill-check/down", Role::Button, "The next mistakes"),
    ("fill-check/run", Role::Button, "Check the fills again"),
    (
        "fill-check/fix-all",
        Role::Button,
        "Fix every mistake that can be fixed",
    ),
    ("fill-check/close", Role::Button, "Close the fill check"),
    ("walk/less", Role::Button, "Shorter stride"),
    ("walk/more", Role::Button, "Longer stride"),
    (
        "walk/measure",
        Role::Button,
        "Measure the stride from the drawings",
    ),
    (
        "walk/foot",
        Role::Slider,
        "Drag the next frame's foot onto this one's",
    ),
    ("walk/peek-less", Role::Button, "The frame before"),
    ("walk/peek-more", Role::Button, "The next frame"),
    ("walk/bg/{n}", Role::Button, "Slide layer {n}"),
    ("walk/repeat", Role::Switch, "Repeat the background"),
    ("walk/shorter", Role::Button, "Loop over fewer frames"),
    ("walk/longer", Role::Button, "Loop over more frames"),
    ("walk/apply", Role::Button, "Apply the walk"),
    ("walk/close", Role::Button, "Close the walk-cycle helper"),
    ("clips/close", Role::Button, "Close animated clips"),
    (
        "strips/sound-lipsync/{n}",
        Role::Button,
        "Lip-sync sound {n}",
    ),
    (
        "strips/sound-record/{n}",
        Role::Button,
        "Record sound from the frame shown ({n})",
    ),
    ("record/level", Role::Image, "Microphone level"),
    (
        "strips/sound-beats/{n}",
        Role::Button,
        "Find beats in sound {n}",
    ),
    (
        "settings/ring/{n}/up",
        Role::Button,
        "Quick ring slot {n}: move up",
    ),
    (
        "settings/ring/{n}/down",
        Role::Button,
        "Quick ring slot {n}: move down",
    ),
    (
        "settings/ring/{n}/out",
        Role::Button,
        "Quick ring slot {n}: remove",
    ),
    ("creator/colour/{n}", Role::ListItem, "Colour {n}"),
    ("navigator/zoom", Role::Slider, "Navigator zoom"),
    (
        "navigator/picture",
        Role::Slider,
        "Navigator: drag to move the view",
    ),
    ("navigator/in", Role::Button, "Zoom in"),
    ("navigator/out", Role::Button, "Zoom out"),
    ("navigator/close", Role::Button, "Close the navigator"),
    ("mixer/size", Role::Slider, "Mixer brush size"),
    ("mixer/pad", Role::Canvas, "Mixer pad"),
    ("mixer/close", Role::Button, "Close the mixer"),
];

fn table() -> &'static HashMap<Id, (Role, String)> {
    static T: OnceLock<HashMap<Id, (Role, String)>> = OnceLock::new();
    T.get_or_init(|| {
        let mut m = HashMap::new();
        for &(w, role, name) in NAMES {
            if w.contains("{n}") {
                for n in 0..200 {
                    m.insert(
                        id(&w.replace("{n}", &n.to_string())),
                        (role, name.replace("{n}", &(n + 1).to_string())),
                    );
                }
            } else {
                m.insert(id(w), (role, name.to_string()));
            }
        }
        m
    })
}

/// Names the pass's unnamed icon widgets.
pub fn apply(f: &mut Frame) {
    let t = table();
    f.name_nodes(|i| t.get(&i).cloned());
}
