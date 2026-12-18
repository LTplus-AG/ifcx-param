# Lever handle

A lever handle for a window or a door, `example.org/hardware/lever-handle` version 1.0.0 by Example
Hardware Ltd, an `IfcDiscreteAccessory`. Its inputs are `projection`, how far the handle stands out
from the leaf (65 mm, from 40 mm to 100 mm), `leverLength`, from the spindle to the end of the lever
(120 mm), `roseDiameter`, the size of the rose (52 mm), and `material`, one material for the whole
handle (the steel of `https://identifier.buildingsmart.org/uri/fish/midas-materials/26/class/STEEL`);
only `projection` has a range. The origin is the centre of the spindle on the face of the leaf, with z
pointing away from the leaf and y along the lever, and the anchor `spindle` marks it. The `Body` is
three rectangular solids: `rose`, a square plate with sides of `roseDiameter`, centred
on the spindle, from the leaf to 10 mm in front of it; `neck`, a bar of 16 mm by 16 mm centred on the
spindle, from the rose to the back of the lever; and `lever`, 20 mm wide in x and centred on the
spindle, 20 mm thick in z with its front face at `projection`, running in y from 8 mm behind the
spindle to `leverLength`. The definition has no derived values,
checks, properties, ports or envelopes.
