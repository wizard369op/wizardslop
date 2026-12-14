# LARPSLOP 0.7.1

FSR 2× frame generation now uses a separate presentation queue by default when you start the game with it enabled. It spaces each pair of pictures using GPU completion times. Your frame generation setting stays as you left it.

The update also adjusts texture layouts during interface capture, orders access to textures that share memory and uses whole buffers for streamed geometry. The last two changes apply even with frame generation off. Whole buffers and the presentation queue use more video memory.

We tested all four changes together on an RX 7900 XTX with FSR 2×. Frame spacing was more even, though occasional stalls remained. We have no comparable measurements with frame generation off or on smaller cards.

To turn off a change, add its line under **Settings → Advanced → Extra switches** and restart the game. If video memory is tight, try the geometry switch first.

- `LARP_GEOMETRY_WHOLE=0` restores sparse geometry buffers where supported.
- `LARP_ALIAS_SYNC=0` restores the previous texture ordering.
- `LARP_FG_HUDLESS_LAYOUT=0` restores the previous interface capture behavior.
- `LARP_FG_PRESENT_QUEUE=0` restores the previous presentation path.

The main screen and Settings → About now include a **Star on GitHub** link that opens the project in your browser.

Keep your shader cache. The translator and cache keys are unchanged from 0.7.0. Upgrades from earlier versions may still need to recompile shaders.
