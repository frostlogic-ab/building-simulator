within BuildingSimulatorReference;
model CoolingCoilSteps "The coil of a room cooler in the air of its room, while its water and its fan change in steps"
  parameter Modelica.Units.SI.MassFraction moisture = 0 "In each kg of the air of the room";
  output Modelica.Units.NonSI.Temperature_degC TRoom = CoolingEquipment.roomCoolerAirIn;
  output Modelica.Units.NonSI.Temperature_degC TWaterIn = CoolingEquipment.roomCoolerWaterIn;

  WaterCoil coil(
    redeclare model Coil = Buildings.Fluid.HeatExchangers.WetCoilCounterFlow,
    power = CoolingEquipment.roomCoolerPower,
    nominalAirFlow = CoolingEquipment.roomCoolerAirFlow,
    nominalAirIn = CoolingEquipment.roomCoolerAirIn,
    nominalWaterIn = CoolingEquipment.roomCoolerWaterIn,
    nominalWaterOut = CoolingEquipment.roomCoolerWaterOut,
    waterVolume = CoolingEquipment.roomCoolerWaterVolume,
    metalMass = CoolingEquipment.roomCoolerMetalMass,
    moisture = moisture);

protected
  Modelica.Blocks.Sources.TimeTable water(
    table = [0, 0; 600, 0; 630, 1; 3000, 1; 3030, 0.5; 6600, 0.5; 6630, 1; 8400, 1; 8430, 0; 10200, 0]);
  Modelica.Blocks.Sources.TimeTable fan(table = [0, 1; 4800, 1; 4830, 0.5; 10200, 0.5]);

equation
  coil.TAirIn = TRoom;
  coil.TWaterIn = TWaterIn;
  connect(water.y, coil.waterShare);
  connect(fan.y, coil.airShare);
end CoolingCoilSteps;
