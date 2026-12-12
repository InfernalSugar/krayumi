# Getting started with the Krayumi app

Krayumi is a free drawing and animation app that also teaches you to draw. This page
takes you from installing it to your first saved and exported drawing.

The app's own Help covers every feature in detail, each with a live preview and a
practice task: press **F1** (or **Help › Help…**) and search for anything.

## 1. Install it

Download the latest beta from the
[releases page](https://github.com/InfernalSugar/krayumi/releases) (the newest
"Krayumi beta" at the top):

- **Windows:** the `…-setup.exe`. Run it; Krayumi appears in the Start menu.
- **Linux:** the `.AppImage`. Make it executable (`chmod +x Krayumi*.AppImage`, or the
  file manager's Properties › "Allow executing") and open it.

Krayumi checks for updates every few hours while it's open and offers new betas in a
pop-up with the full list of what's new.

## 2. The first time it opens

A short setup asks two things:

- **Simple or Studio.** Simple shows seven core tools and one panel, which is easier when
  you're learning. Studio shows everything. You can switch any time with the **Simple |
  Studio** switch in the header.
- **Optional extras:** line layers, screentone, pixel art, the AI critique and drawing
  together. Turn on the ones you want; the rest stay out of the way. You can change them
  later in **File › Settings… › Features**.

Then Krayumi offers a three-minute tour of the basics. Take it: it lights up each part
of the screen as it talks about it. You can take it again from **Help › Take a tour…**.

## 3. Find your way round

- **The header** (top): the start page (the coral pencil), the project's name, the
  **File**, **View** and **Help** menus, the **workspaces**, Undo and Redo, Draw
  together and **Export**.
- **Workspaces:** *Draw* for still pictures, *Animate* with the timeline, *Colour* for
  palettes, *Everything* for all of it, and *Review* for notes on a film. Each keeps its
  own tools and panels. Right-click the workspace tabs to make your own.
- **The tool rail** (left): brush, eraser, fill, selections, transform and more. Hover a
  tool to see its name and key; right-click one to hide it.
- **The canvas** (middle): scroll to zoom, hold **Space** and drag to pan, press **4**
  and **6** to turn it, **H** to mirror the view.
- **The panel** (right): Brushes, Colour, Layers, the Sheet and History. Drag a tab off
  the panel to float it as a card.
- **The timeline** (bottom, in Animate): frames, layers, onion skin and playback.

## 4. Draw something

1. **File › New…** (Ctrl+N) and pick a canvas size.
2. Pick the **Brush** (B) and a brush in the Brushes tab; pick a colour in the Colour tab.
3. Draw. **[** and **]** make the brush smaller and bigger; **Ctrl+Z** undoes.
4. Add a layer in the Layers tab for colour under your lines, and use the
   **Fill** tool (G) to fill shapes.

Not sure what something does? Press **Shift+F1** (guide mode) and hover over it.

## 5. Animate

1. Switch to the **Animate** workspace.
2. Draw the first frame, then press **.** (full stop) for the next frame and draw again.
3. Press **O** for onion skin to see the frames around this one.
4. Press **Shift+Space** to play.

## 6. Save and export

- **File › Save** (Ctrl+S) saves a `.ppstudio` project: every layer, frame, sound and
  setting. It's a plain zip, documented in [the file format](../../crates/ppstudio/FORMAT.md).
- **Export** (top right, Ctrl+E) saves a picture (PNG, JPEG, WebP, TIFF, PDF, PSD), a
  film (MP4, MOV, WebM, GIF, animated PNG), a sprite sheet for games, and more.
- **File › Print…** (Ctrl+P) prints on paper, fitted or at real size.
- While there are unsaved changes, Krayumi keeps a recovery copy every 20 seconds and offers it the next time it opens.

## 7. Learn to draw with it

- **Help › Practice…**: short tasks for every feature, checked as you do them.
- **Help › Drills and lessons…**: drills that score your lines, shapes and proportions,
  with lessons and progress.
- **Check my drawing** compares your drawing with its reference and gives you two or
  three things to fix, measured, not guessed.
- **View › Find references…**: free-to-use pictures to draw from, by topic and difficulty.

## More

- [Keyboard map](KEYBOARD.md): every shortcut.
- [The project file format](../../crates/ppstudio/FORMAT.md).
- Found a bug? The bug button in the header's top-right corner sends a report.
