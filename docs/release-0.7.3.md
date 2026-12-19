# LARPSLOP 0.7.3

**FSR Hybrid 4× on AMD is experimental.** Fast camera turns can leave trails or double outlines around characters and moving objects. We’re still working on image quality. If you see these artifacts, set **Settings → Display → Frame generation** to **2×** for standard FSR frame generation.

To try 4×, enable an upscaler, choose **FSR Hybrid** under **Settings → Display → Advanced graphics → Frame generator**, then select **4×** under **Frame generation**. Hybrid uses more video memory and can increase input delay.

## Launcher and controls

- **Settings → Game → Copy and switch** copies your saves, settings, backups and logs to another drive. The launcher checks the copy before switching. Keep the original until you’ve checked your saves. Move caches separately under **Settings → Advanced → Caches**.
- Bind **Focus mode** in Controls to press both sticks with one key.
- Adjust **Text size** in **Settings → Game**. The launcher also improves keyboard navigation, screen reader support and layout on smaller screens.
- The log distinguishes the frame generation mode you requested from the one that ran. It reports game FPS separately from present calls. Your display may show fewer frames.

Keep your existing caches. This update preserves the shader translator and replacement shaders from 0.7.2. A driver or settings change can still trigger compilation.
