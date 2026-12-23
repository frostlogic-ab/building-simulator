within BuildingSimulatorReference;
package Building "Values from buildings/one-room. Written by validation/run-reference.mjs, do not edit"
  constant Real outdoorTemperature(unit = "degC") = -10
    "building.json outdoor-temperature";
  constant Real roomWidth(unit = "m") = 12.5
    "rooms.json room-1 width_m";
  constant Real roomDepth(unit = "m") = 8
    "rooms.json room-1 depth_m";
  constant Real roomHeight(unit = "m") = 3
    "rooms.json room-1 height_m";
  constant Real windowWidth[5](each unit = "m") = {2.2, 2.2, 2.2, 2.2, 2.2}
    "rooms.json room-1 south windows width_m";
  constant Real windowHeight[5](each unit = "m") = {1.6, 1.6, 1.6, 1.6, 1.6}
    "rooms.json room-1 south windows height_m";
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
  constant Real airFlow(unit = "l/s") = 150
    "equipment.json ahu-1 air-flow";
  constant Real heatRecovery(unit = "%") = 80
    "equipment.json ahu-1 heat-recovery";
  constant Real coilPower(unit = "kW") = 4
    "equipment.json ahu-1 coil-power";
  constant Real coilAirIn(unit = "degC") = 5
    "equipment.json ahu-1 coil-air-in";
  constant Real coilWaterIn(unit = "degC") = 65
    "equipment.json ahu-1 coil-water-in";
  constant Real coilWaterOut(unit = "degC") = 40
    "equipment.json ahu-1 coil-water-out";
  constant Real coilWaterVolume(unit = "l") = 1
    "equipment.json ahu-1 coil-water-volume";
  constant Real coilMetalMass(unit = "kg") = 4
    "equipment.json ahu-1 coil-metal-mass";
  constant Real supplyAirSetpoint(unit = "degC") = 24
    "equipment.json ahu-1 supply-air-setpoint";
  constant Real roomSetpoint(unit = "degC") = 21
    "equipment.json room-unit-1 setpoint";
  constant Real heatingSupplyTemperature(unit = "degC") = 65
    "equipment.json heat-source-1 supply-temperature";
end Building;
