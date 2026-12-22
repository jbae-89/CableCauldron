# CableCauldron features

Everything the plugin does, in one page. For install steps, see the [README](https://github.com/jbae-89/CableCauldron#install).

| Tool | Use it to |
|---|---|
| [Insert Wire](#insert-wire) | Add a wire or cable between two terminals |
| [Route Cable](#route-cable) | Add a cable along curves or edges you drew |
| [Bunch](#bunch) | Bring wires together into one run |
| [Dress](#dress) | Hold a bunched run with ties, tape, lacing, wrap or a jacket |
| [Cables Panel](#edit-a-cable) | List every cable, and edit one |
| [Sample Cables](#sample-cables) | See every cable type side by side |

**Usual order:** Insert Wire for each wire, then Bunch, then Dress.

## Insert Wire

1. Select two terminals: faces, hole or pin edges, or sketch points.
2. Click **Insert Wire**.
3. Set the cable, gauge and colors, and confirm.

The next wire starts with the same settings.

**One cable to several terminals (breakout):** pick the cable's first end, then one terminal for
each conductor, in order. The jacket stops short and each conductor goes to its own terminal.

**Choose where it runs:** under **Run along**, pick faces to follow, edges to go over, or holes
and points to pass through.

**No terminals yet?** Pick nothing, and set a **Length** for a straight piece.

### How it picks a route

- It leaves each terminal straight.
- If there are wire ducts, it uses them. If not, it follows the chassis floor.
- It goes round solid parts and other wires, and never bends tighter than **Minimum bend**.
- If it finds no way through, it draws a straight placeholder and tells you to route it by hand.

## Cable options

| Option | Choices |
|---|---|
| Conductors | 1 to 5, or 1 to 4 twisted pairs |
| Shape | Round, or flat (2 to 5 conductors, 2 to 4 pairs) |
| Gauge | 30 to 6 AWG |
| Sizes | From the gauge, or your own diameters |
| Colors | US AC (NEC), IEC / EU, TIA-568 data, DC / low voltage |
| Jacket | On or off, in any color |
| Twist | On or off, with a lay length |

Copper, insulation and jacket are separate bodies with materials, so mass is calculated for you.

## Ends

Turn on **Terminate** for end A, end B or both, and pick a style:

| Style | Result |
|---|---|
| Solder | Copper through the hole, with a solder joint |
| Crimp ferrule | A ferrule pushed into the terminal's clamp |
| Spade lug | A fork lug flat under the screw |

To leave an end bare, set how much jacket and insulation to strip instead.

## Route Cable

Pick sketch curves, or the edges of one body, and the cable follows them. Pick them in any
order. They must meet end to end.

## Bunch

Pick a body of each wire, then **Bunch**. The wires are laid side by side, touching, and each
leaves the run near its own terminal. Wires with no room to join stay where they were, and the
reply names them.

## Dress

Pick the bunched wires, then **Dress**, and choose:

| Dress with | Result |
|---|---|
| Ties | Cable ties, sized to the bundle |
| Tape | Bands of electrical tape |
| Threading | Lacing cord with lock stitches |
| Sleeve | Spiral wrap |
| Jacket | One outer jacket over the shared run |

**Spacing** sets the gap between ties or tape bands. Dressing the same wires again replaces the
old dress. Wires inside a duct aren't dressed, because the duct holds them.

## Edit a cable

1. Open **Cables Panel**.
2. Click a cable's row, or select the cable in the model.
3. Click **Edit...**, change its settings, and confirm.

**To move a route by hand:** show the cable's route sketch in the browser and drag its points a
little at a time. The straight pieces at the ends stay put.

## Sample Cables

Builds one of every cable type, side by side, with one end stripped.

## Good to know

- Routes avoid solid parts only. Mesh and open imported bodies are ignored.
- Most wires take 1 to 20 seconds. In a crowded design, one can take about a minute.
- Don't change the design while a tool is running, or SolidCraft discards the result.
- Every tool can also be run by an AI agent through SolidCraft's MCP server.

[Known issues and limits](https://github.com/jbae-89/CableCauldron#status) ·
[Report a problem](https://github.com/jbae-89/CableCauldron/issues)
