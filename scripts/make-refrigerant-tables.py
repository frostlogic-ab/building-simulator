"""Makes the table of a refrigerant from CoolProp, and the values that a test checks it with.

    pip install CoolProp==8.1.0
    python scripts/make-refrigerant-tables.py propane

It writes core/data/refrigerants/<name>.json, which ships with the program, and
core/tests/fixtures/refrigerants/<name>.json, which only the tests read. CoolProp itself is
used by developers only.

To add a refrigerant, add it to REFRIGERANTS below.

How the table works
-------------------
Pressure and enthalpy together say everything about a refrigerant, so they are what the table
is entered with. Each row has one pressure. In a row the refrigerant is liquid on one side and
gas on the other:

    far end ... liquid ... near end | mixture | near end ... gas ... far end

- Below the critical pressure the near ends are saturated liquid and saturated gas. The mixture
  between them needs no values of its own: it follows from the two ends.
- Above it there is no mixture. Both near ends are then the same state, the one with the critical
  density. It lies where the properties change fastest, and that is where the columns are closest.

The columns are at fixed shares of the way from the near end to the far end. No cell of the table
therefore crosses a phase boundary, where the properties have a kink. Rows are closer together
around the critical pressure, where the boundary bends.
"""

import argparse
import json
import math
from pathlib import Path

import CoolProp
from CoolProp.CoolProp import PropsSI

ROOT = Path(__file__).resolve().parent.parent
FORMAT_VERSION = 1
KELVIN = 273.15

# Pressures in Pa, temperatures in °C. The lowest temperature must be below that of boiling at the
# lowest pressure. The test range is where the refrigerant is used, and where the test looks.
REFRIGERANTS = {
    'propane': {
        'name': 'Propane',
        'designation': 'R290',
        'fluid': 'Propane',
        'pressure': (0.1e5, 60e5),
        'temperature': (-100.0, 250.0),
        'test_pressure': (0.4e5, 32e5),
        'test_temperature': (-60.0, 130.0),
        # Evaporating and condensing temperature, and K of superheat and subcooling.
        'cycle': (-10.0, 40.0, 5.0, 5.0),
    },
    'carbon-dioxide': {
        'name': 'Carbon dioxide',
        'designation': 'R744',
        'fluid': 'CarbonDioxide',
        'pressure': (6.5e5, 150e5),
        # It freezes at -53 °C at the highest pressure.
        'temperature': (-52.0, 220.0),
        'test_pressure': (10e5, 140e5),
        'test_temperature': (-45.0, 180.0),
        'cycle': (-10.0, 25.0, 8.0, 3.0),
        # Plants work right around its critical point, so the test looks there too. In K.
        'test_around_critical': 2.0,
    },
}

ROW_STEP = 0.05
"""Between two rows, in the natural logarithm of the pressure."""

ROW_RATIO = 0.7
"""Around the critical pressure, each row is this much closer to it than the one before."""

CLOSEST_ROW = 1e-6

LIQUID_COLUMNS = 20
GAS_COLUMNS = 32

COLUMN_POWER = 1.7
"""More than 1 puts the columns closer together at the near end."""


class Fluid:
    def __init__(self, fluid):
        self.fluid = fluid
        self.critical_pressure = self.constant('Pcrit')
        self.critical_density = self.constant('rhocrit')

    def constant(self, name):
        return PropsSI(name, self.fluid)

    def get(self, wanted, first, value, second, other):
        found = PropsSI(wanted, first, value, second, other, self.fluid)
        if not math.isfinite(found):
            raise ValueError(f'{self.fluid}: no {wanted} at {first}={value}, {second}={other}')
        return found

    def near_ends(self, pressure):
        """The enthalpy at the near ends of liquid and gas."""
        if pressure < self.critical_pressure:
            return [self.get('H', 'P', pressure, 'Q', quality) for quality in (0, 1)]
        enthalpy = self.get('H', 'P', pressure, 'D', self.critical_density)
        return [enthalpy, enthalpy]

    def at_end(self, pressure, quality):
        """Temperature in °C, volume and entropy at a near end."""
        if pressure < self.critical_pressure:
            second = ('Q', quality)
        else:
            second = ('D', self.critical_density)
        return self.values('P', pressure, *second)

    def at(self, pressure, enthalpy):
        try:
            return self.values('P', pressure, 'H', enthalpy)
        except ValueError:
            # CoolProp cannot always go from pressure and enthalpy near the critical point. It
            # can from pressure and density, and there the enthalpy only falls with the density.
            return self.values('P', pressure, 'D', self.density(pressure, enthalpy))

    def density(self, pressure, enthalpy):
        low, high = self.critical_density / 4, self.critical_density * 2.5
        for _ in range(80):
            middle = (low + high) / 2
            if self.get('H', 'P', pressure, 'D', middle) > enthalpy:
                low = middle
            else:
                high = middle
        return low

    def values(self, *state):
        return (
            self.get('T', *state) - KELVIN,
            1 / self.get('D', *state),
            self.get('S', *state),
        )


def rows(critical, lowest, highest):
    """The pressures of the table, lowest first."""
    around = {0.0}
    # Here the rows that come closer and closer are ROW_STEP from each other.
    first_distance = distance = ROW_STEP / (1 - ROW_RATIO)
    while distance > CLOSEST_ROW:
        around |= {distance, -distance}
        distance *= ROW_RATIO
    logarithms = {math.log(critical) + it for it in around}
    for direction in (-1, 1):
        at = math.log(critical) + direction * first_distance
        end = math.log(lowest if direction < 0 else highest)
        count = max(1, math.ceil(abs(end - at) / ROW_STEP))
        logarithms |= {at + (end - at) * index / count for index in range(1, count + 1)}
    first, last = math.log(lowest), math.log(highest)
    return [math.exp(it) for it in sorted(logarithms) if first - 1e-9 <= it <= last + 1e-9]


def columns(count):
    return [(index / (count - 1)) ** COLUMN_POWER for index in range(count)]


def rounded(value, digits=7):
    return float(f'{value:.{digits}g}')


def table(settings, fluid):
    pressures = rows(fluid.critical_pressure, *settings['pressure'])
    coldest, hottest = settings['temperature']
    regions = {}
    for region, quality, far_temperature, count in (
        ('liquid', 0, coldest, LIQUID_COLUMNS),
        ('gas', 1, hottest, GAS_COLUMNS),
    ):
        shares = columns(count)
        near_enthalpies, far_enthalpies = [], []
        properties = {'temperature': [], 'volume': [], 'entropy': []}
        for pressure in pressures:
            near = fluid.near_ends(pressure)[quality]
            far = fluid.get('H', 'P', pressure, 'T', far_temperature + KELVIN)
            if (far - near) * (quality - 0.5) <= 0:
                raise ValueError(f'the {region} has no width at {pressure} Pa')
            near_enthalpies.append(rounded(near, 9))
            far_enthalpies.append(rounded(far, 9))
            cells = [fluid.at_end(pressure, quality)]
            cells += [fluid.at(pressure, near + share * (far - near)) for share in shares[1:]]
            for values, column in zip(properties.values(), zip(*cells)):
                values.append([rounded(value) for value in column])
        regions[region] = {
            'shares': [rounded(it) for it in shares],
            'near_enthalpy': near_enthalpies,
            'far_enthalpy': far_enthalpies,
            **properties,
        }
    return {
        'format_version': FORMAT_VERSION,
        'name': settings['name'],
        'designation': settings['designation'],
        'source': f'CoolProp {CoolProp.__version__} (MIT licence), scripts/make-refrigerant-tables.py',
        'units': 'Pa, °C, J/kg, m³/kg, J/(kg·K)',
        'range': {
            'lowest_pressure': rounded(pressures[0], 9),
            'highest_pressure': rounded(pressures[-1], 9),
            'lowest_temperature': coldest,
            'highest_temperature': hottest,
        },
        'critical': {
            'pressure': rounded(fluid.critical_pressure, 9),
            'temperature': rounded(fluid.constant('Tcrit') - KELVIN),
        },
        'gas_constant': rounded(fluid.constant('gas_constant') / fluid.constant('molar_mass')),
        'pressures': [rounded(it, 9) for it in pressures],
        **regions,
    }


def states_around_critical(fluid, around, highest):
    """States up to the pressure `highest`, on isotherms up to `around` K from the critical
    one, from light gas to dense liquid. They are found from temperature and density, because
    pressure and enthalpy hardly tell them apart there."""
    critical = fluid.constant('Tcrit')
    states = []
    for step in range(-8, 9):
        temperature = critical + around * step / 8
        for share in range(30, 181, 5):
            state = ('T', temperature, 'D', fluid.critical_density * share / 100)
            pressure, enthalpy = fluid.get('P', *state), fluid.get('H', *state)
            if pressure > highest:
                break
            values = fluid.values(*state)
            states.append([rounded(it, 9) for it in (pressure, enthalpy, *values)])
    return states


def test_values(settings, fluid, made):
    """What CoolProp says in the middle between the rows and the columns of the table, where the
    table is furthest from its own points."""
    lowest, highest = settings['test_pressure']
    coldest, hottest = settings['test_temperature']
    middles = [math.sqrt(a * b) for a, b in zip(made['pressures'], made['pressures'][1:])]
    middles = [it for it in middles if lowest <= it <= highest]
    saturation, states = [], []
    for index, pressure in enumerate(middles):
        near = fluid.near_ends(pressure)
        if pressure < fluid.critical_pressure:
            liquid, gas = (fluid.at_end(pressure, quality) for quality in (0, 1))
            saturation.append(
                [rounded(it, 9) for it in (pressure, liquid[0], *near, liquid[1], gas[1])]
            )
        if index % 3 != 0:
            continue
        enthalpies = [near[0] + share * (near[1] - near[0]) for share in (0.03, 0.25, 0.8)]
        for quality, region in enumerate(('liquid', 'gas')):
            temperature = (coldest, hottest)[quality] + KELVIN
            far = fluid.get('H', 'P', pressure, 'T', made['range'][
                ('lowest_temperature', 'highest_temperature')[quality]] + KELVIN)
            limit = fluid.get('H', 'P', pressure, 'T', temperature)
            shares = made[region]['shares']
            for a, b in zip(shares, shares[1:]):
                enthalpy = near[quality] + (a + b) / 2 * (far - near[quality])
                if (limit - enthalpy) * (quality - 0.5) > 0:
                    enthalpies.append(enthalpy)
        for enthalpy in enthalpies:
            values = fluid.at(pressure, enthalpy)
            states.append([rounded(it, 9) for it in (pressure, enthalpy, *values)])

    around = settings.get('test_around_critical')
    if around is not None:
        states += states_around_critical(fluid, around, highest)

    evaporating, condensing, superheat, subcooling = settings['cycle']
    low, high = (fluid.get('P', 'T', it + KELVIN, 'Q', 1) for it in (evaporating, condensing))
    suction = ('P', low, 'T', evaporating + superheat + KELVIN)
    entropy = fluid.get('S', *suction)
    cycle = {
        'low_pressure': low,
        'high_pressure': high,
        'suction_enthalpy': fluid.get('H', *suction),
        'suction_density': fluid.get('D', *suction),
        'isentropic_enthalpy': fluid.get('H', 'P', high, 'S', entropy),
        'isentropic_density': fluid.get('D', 'P', high, 'S', entropy),
        'liquid_enthalpy': fluid.get('H', 'P', high, 'T', condensing - subcooling + KELVIN),
    }
    return {
        'source': made['source'],
        'saturation_columns': ['pressure', 'temperature', 'liquid_enthalpy', 'gas_enthalpy',
                               'liquid_volume', 'gas_volume'],
        'saturation': saturation,
        'state_columns': ['pressure', 'enthalpy', 'temperature', 'volume', 'entropy'],
        'states': states,
        'cycle': {
            'evaporating_temperature': evaporating,
            'condensing_temperature': condensing,
            'superheat': superheat,
            'subcooling': subcooling,
            **{name: rounded(value, 9) for name, value in cycle.items()},
        },
    }


def write(path, content):
    """As JSON with each row of numbers on a line of its own."""

    def text(value, indent):
        deeper = indent + '  '
        if isinstance(value, dict):
            items = [f'{deeper}{json.dumps(key)}: {text(it, deeper)}' for key, it in value.items()]
            return '{\n' + ',\n'.join(items) + f'\n{indent}}}'
        if isinstance(value, list) and value and isinstance(value[0], list):
            return '[\n' + ',\n'.join(deeper + text(it, deeper) for it in value) + f'\n{indent}]'
        return json.dumps(value, ensure_ascii=False)

    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text(content, '') + '\n', encoding='utf-8', newline='\n')
    print(f'{path}: {path.stat().st_size / 1000:.0f} kB')


def main():
    parser = argparse.ArgumentParser(description='Makes the table of a refrigerant from CoolProp.')
    parser.add_argument('refrigerant', choices=REFRIGERANTS)
    name = parser.parse_args().refrigerant
    settings = REFRIGERANTS[name]
    fluid = Fluid(settings['fluid'])
    made = table(settings, fluid)
    write(ROOT / 'core/data/refrigerants' / f'{name}.json', made)
    write(
        ROOT / 'core/tests/fixtures/refrigerants' / f'{name}.json',
        test_values(settings, fluid, made),
    )


if __name__ == '__main__':
    main()
