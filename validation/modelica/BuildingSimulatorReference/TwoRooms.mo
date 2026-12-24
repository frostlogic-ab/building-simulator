within BuildingSimulatorReference;
package TwoRooms "Values from buildings/two-rooms. Written by validation/run-reference.mjs, do not edit"
  constant Real outdoorTemperature(unit = "degC") = -10
    "building.json outdoor-temperature";
  constant Real latitude(unit = "deg") = 59.33
    "building.json location latitude_deg";
  constant Real longitude(unit = "deg") = 18.07
    "building.json location longitude_deg";
  constant Real hoursAheadOfUtc(unit = "h") = 1
    "building.json location utc_offset_h";
  constant Real weatherStart(unit = "d") = 16
    "building.json weather from, in days after 1 January";
  constant Real roomWidth[2](each unit = "m") = {8, 6}
    "rooms.json width_m of each room";
  constant Real roomDepth[2](each unit = "m") = {5, 5}
    "rooms.json depth_m of each room";
  constant Real roomHeight[2](each unit = "m") = {3, 3}
    "rooms.json height_m of each room";
  constant Real officeSouthWindowWidth[2](each unit = "m") = {2.2, 2.2}
    "rooms.json office south windows width_m";
  constant Real officeSouthWindowHeight[2](each unit = "m") = {1.6, 1.6}
    "rooms.json office south windows height_m";
  constant Real cornerSouthWindowWidth[1](each unit = "m") = {2.2}
    "rooms.json corner-office south windows width_m";
  constant Real cornerSouthWindowHeight[1](each unit = "m") = {1.6}
    "rooms.json corner-office south windows height_m";
  constant Real cornerEastWindowWidth[1](each unit = "m") = {2.2}
    "rooms.json corner-office east windows width_m";
  constant Real cornerEastWindowHeight[1](each unit = "m") = {1.6}
    "rooms.json corner-office east windows height_m";
  constant Real outsideWallThickness[3](each unit = "m") = {0.013, 0.15, 0.12}
    "constructions.json outside-wall thickness_m";
  constant Real outsideWallConductivity[3](each unit = "W/(m.K)") = {0.16, 0.03, 1.4}
    "constructions.json outside-wall conductivity_w_mk";
  constant Real outsideWallDensity[3](each unit = "kg/m3") = {800, 40, 2240}
    "constructions.json outside-wall density_kg_m3";
  constant Real outsideWallHeatCapacity[3](each unit = "J/(kg.K)") = {1090, 1200, 840}
    "constructions.json outside-wall heat_capacity_j_kgk";
  constant Real innerWallThickness[3](each unit = "m") = {0.013, 0.07, 0.013}
    "constructions.json inner-wall thickness_m";
  constant Real innerWallConductivity[3](each unit = "W/(m.K)") = {0.16, 0.03, 0.16}
    "constructions.json inner-wall conductivity_w_mk";
  constant Real innerWallDensity[3](each unit = "kg/m3") = {800, 40, 800}
    "constructions.json inner-wall density_kg_m3";
  constant Real innerWallHeatCapacity[3](each unit = "J/(kg.K)") = {1090, 1200, 1090}
    "constructions.json inner-wall heat_capacity_j_kgk";
  constant Real floorThickness[4](each unit = "m") = {0.022, 0.02, 0.2, 0.02}
    "constructions.json floor thickness_m";
  constant Real floorConductivity[4](each unit = "W/(m.K)") = {0.12, 0.03, 1.4, 0.03}
    "constructions.json floor conductivity_w_mk";
  constant Real floorDensity[4](each unit = "kg/m3") = {540, 40, 2240, 40}
    "constructions.json floor density_kg_m3";
  constant Real floorHeatCapacity[4](each unit = "J/(kg.K)") = {1210, 1200, 840, 1200}
    "constructions.json floor heat_capacity_j_kgk";
  constant Real paneThickness[3](each unit = "m") = {0.004, 0.004, 0.004}
    "constructions.json triple-glazed panes thickness_m";
  constant Real paneConductivity[3](each unit = "W/(m.K)") = {1, 1, 1}
    "constructions.json triple-glazed panes conductivity_w_mk";
  constant Real paneEmissivityOutside[3](each unit = "1") = {0.84, 0.03, 0.03}
    "constructions.json triple-glazed panes emissivity_outside";
  constant Real paneEmissivityInside[3](each unit = "1") = {0.84, 0.84, 0.84}
    "constructions.json triple-glazed panes emissivity_inside";
  constant Real gapThickness[2](each unit = "m") = {0.016, 0.016}
    "constructions.json triple-glazed gaps thickness_m";
  constant Real gapArgonShare[2](each unit = "1") = {0.9, 0.9}
    "constructions.json triple-glazed gaps gas_share";
  constant Real frameAreaShare(unit = "1") = 0.25
    "constructions.json triple-glazed frame area_share";
  constant Real frameUValue(unit = "W/(m2.K)") = 1.4
    "constructions.json triple-glazed frame u_value_w_m2k";
  constant Real gValue(unit = "1") = 0.5
    "constructions.json triple-glazed g_value";
  constant Real roomSetpoint(unit = "degC") = 21
    "equipment.json room-unit-1 setpoint";
  constant Real radiatorPower[2](each unit = "kW") = {0.5, 0.6}
    "equipment.json power of each radiator";
  constant Real radiatorValveKvs[2](each unit = "m3/h") = {0.16, 0.16}
    "equipment.json valve-kvs of each radiator";
  constant Real radiatorWaterIn(unit = "degC") = 55
    "equipment/radiator/equipment.json radiator water-in";
  constant Real radiatorWaterOut(unit = "degC") = 45
    "equipment/radiator/equipment.json radiator water-out";
  constant Real radiatorRoom(unit = "degC") = 20
    "equipment/radiator/equipment.json radiator room";
  constant Real radiatorPressureDrop(unit = "kPa") = 0.5
    "equipment/radiator/equipment.json radiator water-pressure-drop";
  constant Real radiatorExponent(unit = "1") = 1.3
    "equipment/radiator/equipment.json radiator exponent";
  constant Real radiatorRadiation(unit = "%") = 30
    "equipment/radiator/equipment.json radiator radiation";
  constant Real radiatorWaterContent(unit = "l/kW") = 3.5
    "equipment/radiator/equipment.json radiator water-content";
  constant Real radiatorMetalContent(unit = "kg/kW") = 20
    "equipment/radiator/equipment.json radiator metal-content";
  constant Real heatingPower(unit = "kW") = 2
    "equipment.json substation-1 heating-power";
  constant Real districtWaterIn(unit = "degC") = 100
    "equipment.json substation-1 district-water-in";
  constant Real districtWaterOut(unit = "degC") = 48
    "equipment.json substation-1 district-water-out";
  constant Real buildingWaterIn(unit = "degC") = 45
    "equipment.json substation-1 building-water-in";
  constant Real buildingWaterOut(unit = "degC") = 55
    "equipment.json substation-1 building-water-out";
  constant Real exchangerWaterVolume(unit = "l") = 0.1
    "equipment.json substation-1 exchanger-water-volume";
  constant Real exchangerMetalMass(unit = "kg") = 0.5
    "equipment.json substation-1 exchanger-metal-mass";
  constant Real primaryPressureDrop(unit = "kPa") = 20
    "equipment/district-heating-substation/equipment.json heat-exchanger primary-pressure-drop";
  constant Real secondaryPressureDrop(unit = "kPa") = 10
    "equipment/district-heating-substation/equipment.json heat-exchanger secondary-pressure-drop";
  constant Real controlValveKvs(unit = "m3/h") = 0.1
    "equipment.json substation-1 control-valve-kvs";
  constant Real districtValveKvs(unit = "m3/h") = 1
    "equipment.json substation-1 shut-off-valve-kvs";
  constant Real heatMeterKvs(unit = "m3/h") = 1.2
    "equipment.json substation-1 heat-meter-kvs";
  constant Real pumpFlow(unit = "l/s") = 0.048
    "equipment.json substation-1 pump-flow";
  constant Real pumpPressure(unit = "kPa") = 20
    "equipment.json substation-1 pump-pressure";
  constant Real supplySetpoint(unit = "degC") = 55
    "equipment.json substation-1 supply-setpoint";
  constant Real districtHighest(unit = "degC") = 100
    "equipment.json district-heating-1 highest-temperature";
  constant Real districtColdestOutdoor(unit = "degC") = -13.3
    "equipment.json district-heating-1 coldest-outdoor";
  constant Real districtLowest(unit = "degC") = 65
    "equipment.json district-heating-1 lowest-temperature";
  constant Real districtMildestOutdoor(unit = "degC") = 15
    "equipment.json district-heating-1 mildest-outdoor";
  constant Real districtPressure(unit = "kPa") = 200
    "equipment.json district-heating-1 pressure";
  constant Real shutOffValveKvs(unit = "m3/h") = 4
    "equipment.json shut-off-valve-1 kvs";
  constant Real bypassKvs(unit = "m3/h") = 0.1
    "equipment.json bypass-1 kvs";
end TwoRooms;
