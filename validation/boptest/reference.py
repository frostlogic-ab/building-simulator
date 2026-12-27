"""Runs a BOPTEST test case with its own control, and prints a curve as CSV.

run-reference.mjs starts this in the container of the Dockerfile. It uses TestCase, the part
of BOPTEST that its web service passes every request on to, so no server is needed.

    python reference.py FIRST_DAY DAYS

Days are counted from 0, the 1st of January. Each row has the values at its time, but
powers and flows are the mean of the time since the row before it.
"""

import logging
import os
import sys

import numpy as np

# Of the readings that BOPTEST keeps, and of the rows here, in s.
READ_EVERY = 30
ROW_EVERY = 900
DAY = 86400

KELVIN = -273.15
# The name here, its unit, the variables that are added up, a factor and what is added then,
# the decimals, and whether it is a mean.
COLUMNS = [
    # What the case gives to the building.
    ("outdoor_air", "°C", ["weaSta_reaWeaTDryBul_y"], 1, KELVIN, 3, False),
    ("humidity", "%", ["weaSta_reaWeaRelHum_y"], 100, 0, 2, False),
    ("direct_sun", "W/m²", ["weaSta_reaWeaHDirNor_y"], 1, 0, 2, False),
    ("diffuse_sun", "W/m²", ["weaSta_reaWeaHDifHor_y"], 1, 0, 2, False),
    ("people", "1", ["mod.gaiOcc.y"], 1, 0, 2, False),
    ("room_setpoint", "°C", ["mod.oveTZonSet.y"], 1, KELVIN, 2, False),
    # What the building does.
    ("room_air", "°C", ["reaTZon_y"], 1, KELVIN, 3, False),
    ("room_mean_radiant", "°C", ["mod.ou44Bdg.heaPorRad.T"], 1, KELVIN, 3, False),
    ("co2", "ppm", ["reaCO2Zon_y"], 1, 0, 1, False),
    ("after_wheel", "°C", ["ahu_reaTHeaRec_y"], 1, KELVIN, 3, False),
    ("supply_air", "°C", ["ahu_reaTSupAir_y"], 1, KELVIN, 3, False),
    ("supply_water", "°C", ["dh_reaTSupHyd_y"], 1, KELVIN, 3, False),
    ("return_water", "°C", ["dh_reaTRetHyd_y"], 1, KELVIN, 3, False),
    ("air_flow", "m³/s", ["ahu_reaFloSupAir_y"], 1, 0, 4, True),
    ("fan_speed", "1", ["mod.ahu.fanSu.y"], 1, 0, 4, True),
    ("district_heat", "W", ["reaQHea_y"], 1, 0, 0, True),
    ("radiator_heat", "W", ["mod.rad.Q_flow"], -1, 0, 0, True),
    ("coil_heat", "W", ["mod.ahu.coil.Q1_flow"], 1, 0, 0, True),
    ("fan_power", "W", ["ahu_reaPFanSup_y", "ahu_reaPFanExt_y"], 1, 0, 1, True),
    ("pump_power", "W", ["reaPPum_y"], 1, 0, 1, True),
]


def main():
    first_day, days = (int(it) for it in sys.argv[1:])
    # BOPTEST and the solver print to the standard output, which must have only the curve.
    curve = os.fdopen(os.dup(1), "w", encoding="utf-8")
    os.dup2(2, 1)
    from testcase import TestCase

    case = TestCase("testcases/singlezone_commercial_hydronic/models/wrapped.fmu")
    logging.getLogger().setLevel(logging.WARNING)
    # A client sees only some of the variables. The others say where a difference comes from.
    inside = [name for _, _, names, *_ in COLUMNS for name in names if name.startswith("mod.")]
    metadata = case._get_var_metadata

    def without_units(fmu, names, inputs=False):
        """BOPTEST stops at a variable without a unit, and some of these have none."""
        known = metadata(fmu, [it for it in names if it not in inside], inputs)
        return known | {name: {} for name in names if name in inside}

    case._get_var_metadata = without_units
    case.output_names += inside
    case.options["filter"] += inside
    must(case.set_step(DAY))
    # The scenarios of BOPTEST begin like this too, with a week that they do not show.
    must(case.initialize(first_day * DAY, 0))
    for _ in range(days):
        must(case.advance({}))

    names = sorted({name for _, _, names, *_ in COLUMNS for name in names})
    kept = case.y_store
    time = np.array(kept["time"])
    # An event is written twice. The later one, after the event, wins.
    last = np.append(np.diff(time) > 0, True)
    time = time[last]
    values = {name: np.array(kept[name])[last] for name in names}
    count = days * DAY // READ_EVERY + 1
    if not np.allclose(time, first_day * DAY + READ_EVERY * np.arange(count)):
        raise SystemExit("BOPTEST gave other times than expected")

    each = ROW_EVERY // READ_EVERY
    columns = []
    for _, _, variables, factor, added, decimals, is_mean in COLUMNS:
        value = sum(values[name] for name in variables) * factor + added
        rows = value[::each].copy()
        if is_mean:
            # Between two readings the value follows a straight line.
            parts = (value[1:] + value[:-1]) / 2
            rows[1:] = parts.reshape(-1, each).mean(axis=1)
        columns.append([f"{it + 0.0:.{decimals}f}" for it in np.round(rows, decimals) + 0.0])
    print(",".join(["time [s]", *(f"{name} [{unit}]" for name, unit, *_ in COLUMNS)]), file=curve)
    for at, *row in zip(time[::each], *columns):
        print(",".join([f"{at:.0f}", *row]), file=curve)
    curve.close()


def must(answer):
    status, message, payload = answer
    if status != 200:
        raise SystemExit(message)
    return payload


main()
