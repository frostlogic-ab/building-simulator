within BuildingSimulatorReference;
package CoolingEquipment "Values from equipment. Written by validation/run-reference.mjs, do not edit"
  constant Real roomCoolerPower(unit = "kW") = 8
    "equipment/room-cooler/equipment.json default power";
  constant Real roomCoolerAirFlow(unit = "l/s") = 1500
    "equipment/room-cooler/equipment.json default air-flow";
  constant Real roomCoolerAirIn(unit = "degC") = 24
    "equipment/room-cooler/equipment.json coil air-in";
  constant Real roomCoolerWaterIn(unit = "degC") = 14.5
    "equipment/room-cooler/equipment.json coil water-in";
  constant Real roomCoolerWaterOut(unit = "degC") = 17.5
    "equipment/room-cooler/equipment.json coil water-out";
  constant Real roomCoolerWaterVolume(unit = "l") = 6
    "equipment/room-cooler/equipment.json default coil-water-volume";
  constant Real roomCoolerMetalMass(unit = "kg") = 25
    "equipment/room-cooler/equipment.json default coil-metal-mass";
  constant Real dryCoolerPower(unit = "kW") = 42
    "equipment/dry-cooler/equipment.json default power";
  constant Real dryCoolerAirFlow(unit = "l/s") = 7000
    "equipment/dry-cooler/equipment.json default air-flow";
  constant Real dryCoolerAirIn(unit = "degC") = 30
    "equipment/dry-cooler/equipment.json coil air-in";
  constant Real dryCoolerWaterIn(unit = "degC") = 40
    "equipment/dry-cooler/equipment.json coil water-in";
  constant Real dryCoolerWaterOut(unit = "degC") = 35
    "equipment/dry-cooler/equipment.json coil water-out";
  constant Real dryCoolerWaterVolume(unit = "l") = 25
    "equipment/dry-cooler/equipment.json default coil-water-volume";
  constant Real dryCoolerMetalMass(unit = "kg") = 120
    "equipment/dry-cooler/equipment.json default coil-metal-mass";
  constant Real tankVolume(unit = "l") = 750
    "equipment/buffer-tank/equipment.json default volume";
  constant Real tankHeight(unit = "m") = 1.75
    "equipment/buffer-tank/equipment.json default height";
  constant Real tankHeatLoss(unit = "W/K") = 3
    "equipment/buffer-tank/equipment.json default heat-loss";
  constant Real tankWaterFlow(unit = "l/s") = 2.08
    "equipment/buffer-tank/equipment.json default water-flow";
end CoolingEquipment;
