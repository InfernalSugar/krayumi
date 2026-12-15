A speed update. Most of the drawing work moved from the processor to the graphics card, so big brushes, big canvases and many layers should feel much smoother. This beta also has new cards for the canvas-first look, drawing from pictures, better warm-ups and a log you can attach to bug reports.

## Big brushes no longer lag
- Strokes on masks, adjustment layers and styled layers are now painted by the graphics card. Before, these strokes were painted on the processor and lagged with big brushes.
- Strokes in a sketchbook, and clone and heal strokes, are painted by the graphics card too.
- Strokes inside a selection, including a soft (feathered) selection, are painted by the graphics card.
- Wrap-around mode strokes are painted by the graphics card.
- Bristle smear and Deform strokes are painted by the graphics card.
- Brush blend modes, glazes and dual brushes are painted by the graphics card.
- Big smudging brushes, like Chalk chunks at a large size, stay on the graphics card instead of dropping back to the processor for the whole stroke.
- Snapping a stroke to a shape no longer freezes the window with a big brush. Snapping used to repaint the whole stroke on the processor, which took seconds for big strokes.
- Smudging strokes on line layers are redrawn by the graphics card after an edit, except right by the canvas edge.
- Line-layer redraws that reach past the canvas edge stay on the graphics card.

## Smoother drawing
- Each frame is drawn without the app waiting for the graphics card, so the pen and the window keep moving while the card works.
- Your pen's movements are handed to the graphics card once a frame instead of on every sample. Fast pens (1000 samples a second) cost far less.
- Nothing is read back from the graphics card while your pen is down.
- The first press with a new brush after an update no longer waits about 0.4 seconds while the graphics card gets ready. That now happens once the window opens.
- Lifting the pen after a big stroke is shorter. Most of the stroke is read back while you draw.
- The graphics card's set-up is kept between runs, so the app starts faster after the first time.

## Line drawn ahead of the pen
- A short tail is drawn just ahead of the pen tip, where your pen is about to go, so the line feels closer to the pen. The next frame replaces it with the real stroke, so the tail is never painted.
- It works with the Brush tool, with steady lines and symmetry off. It's skipped for the eraser, smudging brushes and snapped shapes.
- It's on by default. Turn it off in Settings › Pen and canvas › Draw ahead of the pen if it overshoots on sharp turns.

## Soft selections hold a stroke in whole
- A soft (feathered) selection now holds a stroke in as a whole, as other paint apps do. Before, the soft edge faded the more you drew near it.

## Groups and layer styles
- Groups with their own blend mode are put together by the graphics card. They used to send the whole picture back to the processor.
- Layer styles (stroke, shadow and glow) are made by the graphics card. Inner effects, filters, tone and motion still use the processor.

## Large projects and graphics memory
- The layers' graphics memory is now sized from what your graphics card says it has free, instead of a fixed 920 MB. Big projects with many layers at 4K stay on the graphics card instead of falling back to the slow path.
- If the graphics card ever runs short, the app stops growing instead of failing, and starts lower next time. Each clean exit raises the limit again.
- Hidden layers are no longer sent to the graphics card. Show one again and it comes back from the app's own copy.

## Fewer crashes
- The graphics, brush and app code no longer crash on missing data, empty lists or bad files. About 120 places now skip the step or report an error instead of closing the app.

## App log for bug reports
- The app keeps a log of each run, so problems can be traced. The last 6 runs are kept, and each log stops at 2 MB. Your drawings and file contents are never logged, and your home folder is written as ~.
- The bug report window has an "Attach the app's log" switch, off by default. When it's on, you see how many lines will be sent and the newest three, before anything is sent.
- The log notes how each stroke felt: the time from pen to screen, the slowest frame and where its time went. A bug report puts your 3 slowest strokes at the top.

## Canvas-first cards
- The Brushes, Colour and Layers buttons now open the new cards from the design, instead of the old side-panel tabs:
  - Brushes: kinds listed on the left (Favourites, Recent, My brushes, sets, library), and brushes as rows with a wide stroke preview, name and kind. Search and + (new brush, import, texture, image hose) are at the top.
  - Colour: Square, Wheel, Sliders, Mixer and Palettes, with the previous colour, hex, Gamut, Recent and palettes.
  - Layers: a + menu with every kind of new layer, and rows with picture, name, kind, blend and a shown tick. Opacity is at the foot.
- One card is open at a time. A tap outside or Escape puts it away, and a tap off a card's menu closes the menu.
- In the New brush window, a long group of settings now scrolls inside the window instead of running over the canvas.
- Mannequin: Pop in works again when the pose room fills the window.

## Drawing from pictures
- Help › Drills and lessons… › Pictures:
  - Daily challenge: one picture a day, the same for everyone. It keeps your score and the days in a row.
  - Timed drawing: one picture from a category, untimed or from 30 seconds to 10 minutes.
  - Gesture session: 5, 10 or 20 pictures at 30 seconds, 1 minute or 2 minutes each, with a summary at the end.
- The 30-second gesture, Contour in one minute and Blind contour drills now use a real photo, with a drawn subject offline.
- Pictures come from the reference finder (free-to-use pictures from museums, NASA, parks and Wikimedia), with their credit under them.

## Warm-ups
- Each warm-up round now starts clear. Before, a snapped shape from the last round could bring its pixels back.
- Opening or making a project ends a running drill.
- Five new warm-up drills: Squares from every angle, Circles in one go, C and S curves, Quick hatching and Scribble values.
- Warm-up has its own card on the start page, under New.
