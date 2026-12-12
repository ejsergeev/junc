<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
  <!-- SPDX-License-Identifier: GPL-3.0-or-later -->
  <title>JUNC</title>
  <desc>JUNC's mark in the theme's colors: a frame with two ports in its corners, joined by one stepped Link, in the main color, each piece with a hard shadow.</desc>
  <defs>
    <linearGradient id="main" x1="0" y1="0" x2="1" y2="1">
      <stop stop-color="{{ icon_main }}"/>
      <stop offset="1" stop-color="{{ icon_main_end }}"/>
    </linearGradient>
  </defs>
  <g transform="translate(256 256) scale(1.2) translate(-256 -256)">
    <!-- The frame; one hard shadow, as Omarchy's terminals. -->
    <rect x="84" y="84" width="344" height="344" rx="26" fill="{{ icon_shadow }}" transform="translate(0 8)"/>
    <rect x="84" y="84" width="344" height="344" rx="26" fill="{{ icon_body }}" stroke="{{ icon_edge }}" stroke-width="3"/>
    <!-- The mark on the 24 unit grid of junc.svg: frame 1..23 fills 84..428. -->
    <g transform="translate(84 84) scale(15.636) translate(-1 -1)">
      <g fill="{{ icon_shadow }}" stroke="{{ icon_shadow }}" transform="translate(0 .5)">
        <rect x="5" y="5" width="4" height="4" stroke="none"/>
        <rect x="15" y="15" width="4" height="4" stroke="none"/>
        <path d="M9 7h4v10h2" fill="none" stroke-width="2"/>
      </g>
      <path d="M9 7h4v10h2" fill="none" stroke="{{ icon_main }}" stroke-width="2"/>
      <rect x="5" y="5" width="4" height="4" rx=".3" fill="url(#main)"/>
      <rect x="15" y="15" width="4" height="4" rx=".3" fill="url(#main)"/>
    </g>
  </g>
</svg>
