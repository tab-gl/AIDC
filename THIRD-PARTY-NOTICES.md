# Third-party notices

AIDC vendors or adapts a small number of open-source components. Their notices are reproduced
here so the repository remains compliant when the frontend is redistributed as part of the
product.

## ReactBits Glass Surface (`src/ui/GlassSurface.tsx`, `src/ui/GlassSurface.css`)

Upstream: <https://reactbits.dev/components/glass-surface> by David Haz
(<https://github.com/DavidHDev/react-bits>). Vendored with TypeScript strict-mode fixes,
per-instance SVG ids, and defensive guards; the visual behaviour follows upstream.

License: MIT + Commons Clause License Condition v1.0. The component is used as part of this
application and is not sold, sublicensed, or redistributed on its own.

```
MIT + Commons Clause License Condition v1.0

Copyright (c) 2026 David Haz

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, and distribute the Software **as part of an application, website, or product**, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

## Commons Clause Restriction

You may use this Software, including for any commercial purpose, **so long as you do not sell, sublicense, or redistribute the components themselves-whether alone, in a bundle, or as a ported version.**

The same restriction covers the React Bits tools (Background Studio, Texture Lab, Shape Magic, Center Stage, Sound Lab and any tools added later) and the sounds in the sound library. **You may not sell, sublicense, or redistribute the tools or the sounds themselves, or offer the tools or a substantially similar copy of them as a hosted service-whether alone, in a bundle, or as a ported version.**

What you make with the tools is yours to use. You can use exported code, images, videos, and audio files in any personal or commercial application, website, or product, including paid ones. **You may not sell or redistribute the exports on their own, either individually or as the product itself, such as a sound, texture, background, or template pack.**

## No Warranty

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## glisse (`glisse` npm dependency)

Upstream: <https://glisse.kelvinzhang.com> by Kelvin Zhang
(<https://github.com/0kzh/glisse>). Used unmodified for the drawer tab bar, segmented
controls and switches.

```
MIT License

Copyright (c) 2026 Kelvin Zhang

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Solar Icons (`@solar-icons/react` npm dependency)

Icons by [480 Design](https://www.figma.com/community/file/1166831539721848736), distributed for React by
Saoudi Hakim (<https://github.com/saoudi-h/solar-icons>, MIT for the wrapper package). The console uses the
unmodified Outline and Bold styles. Licensed under the Creative Commons Attribution 4.0 International License
(<https://creativecommons.org/licenses/by/4.0/>). Attribution: "Solar Icons by 480 Design".

## Componentry Alert (`src/ui/Alert.tsx`)

Upstream: <https://componentry.design/components/alert> by Dan Hedgecock and Phillip
Sauerbeck (<https://github.com/crystal-ball/componentry>). Adapted to the console's tokens:
the `role="alert"` container, the screen-reader-only title, the `mounted="visible"`
unmount-on-deactivate behaviour and the `Alert.Close` affordance follow upstream, while the
`C9Y-*` stylesheet is replaced by the AIDC palette and a Solar glyph.

License: MIT.

```
MIT License

Copyright (c) 2026 Dan Hedgecock, Phillip Sauerbeck

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Other adapted work

`src/ui/PixelBlast.tsx` is a small canvas rebuild of the ReactBits Pixel Blast background
(<https://reactbits.dev/backgrounds/pixel-blast>). `src/ui/SplitText.tsx` and
`src/ui/motion.tsx`'s `BlurIn` follow ReactBits' Split Text and Blur In components, and
`src/ui/AnimatedGrid.tsx` is a CSS rebuild of ReactBits' Animated Grid
(<https://reactbits.dev/backgrounds/animated-grid>). None of these are substantial copies
of upstream code; all are used only as part of this application.

