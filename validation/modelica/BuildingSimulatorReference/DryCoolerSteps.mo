within BuildingSimulatorReference;
model DryCoolerSteps "The coil of a dry cooler, on a hot day and then on a mild one, while its fans and its brine change in steps"
  output Modelica.Units.NonSI.Temperature_degC TOutdoor = outdoor.y;
  output Modelica.Units.NonSI.Temperature_degC TBrineIn = brineIn.y;

  WaterCoil coil(
    power = CoolingEquipment.dryCoolerPower,
    nominalAirFlow = CoolingEquipment.dryCoolerAirFlow,
    nominalAirIn = CoolingEquipment.dryCoolerAirIn,
    nominalWaterIn = CoolingEquipment.dryCoolerWaterIn,
    nominalWaterOut = CoolingEquipment.dryCoolerWaterOut,
    waterVolume = CoolingEquipment.dryCoolerWaterVolume,
    metalMass = CoolingEquipment.dryCoolerMetalMass);

protected
  constant Real hot = CoolingEquipment.dryCoolerAirIn;
  constant Real warm = CoolingEquipment.dryCoolerWaterIn;
  Modelica.Blocks.Sources.TimeTable fans(
    table = [0, 1; 1800, 1; 1810, 0.5; 3600, 0.5; 3610, 0.25; 5400, 0.25; 5410, 1; 7200, 1; 7210, 0.3; 9000, 0.3]);
  Modelica.Blocks.Sources.TimeTable brine(
    table = [0, 1; 5400, 1; 5410, 0.5; 7200, 0.5; 7210, 1; 9000, 1]);
  Modelica.Blocks.Sources.TimeTable outdoor(table = [0, hot; 7200, hot; 7210, 10; 9000, 10]);
  Modelica.Blocks.Sources.TimeTable brineIn(table = [0, warm; 7200, warm; 7210, 30; 9000, 30]);

equation
  coil.TAirIn = TOutdoor;
  coil.TWaterIn = TBrineIn;
  connect(brine.y, coil.waterShare);
  connect(fans.y, coil.airShare);
end DryCoolerSteps;
