# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

(The shipped surfaces are a GTK4/libadwaita window and a GNOME Shell extension. `web` applies to the HTML prototype in `design/prototype`, which sets the design they follow.)

## Users
Someone on a GNOME laptop with limited memory who works in many apps and terminals at once. They look at the top bar all day and open the window when something feels slow.

## Product Purpose
Show at a glance what uses CPU, memory, GPU, disk, network and battery, find programs left running by mistake, and stop them there. Perch itself must use very little memory.

## Positioning
Finds forgotten programs and says why each one counts as forgotten, without root.

## Capabilities and Constraints
- Any Linux distribution with GNOME 45 to 51 and libadwaita 1.5. Packages for Fedora, Ubuntu and Arch.
- Every action works from the keyboard.
- Protected apps can never be stopped. Stopping needs a second press.
- Root is optional, asked for in the app, and only reads.
- Lines the machine does not report are left out.

## Brand Commitments
The name Perch and its existing icon. Native GNOME look, light and dark. The GNOME Resources app is the owner's reference for sidebar graphs and complete per-resource information.

## Product Principles
1. Answer "is it fine, and if not, what is causing it?" before showing numbers.
2. Every figure leads to the app behind it, and to Stop.
3. One place for each thing.
4. Say it in plain words.

## Accessibility & Inclusion
Full keyboard use, visible focus, status never by colour alone, 4.5:1 text contrast.
