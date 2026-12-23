within BuildingSimulatorReference;
model UnitWithRoom "The whole unit with the room and the heating water. Without an event it settles at steady heating"
  constant Modelica.Units.SI.Time never = 1e12;
  parameter Modelica.Units.SI.Time heatingShut = never "Someone closes the shut-off valve";
  parameter Modelica.Units.SI.Time unitStopped = never "The fans stop, and the control valve closes";
  parameter Modelica.Units.SI.Time wheelStopped = never "The wheel stops, the fans go on";
  parameter Modelica.Units.SI.Time stopDuration = 60 "For the fans and the wheel to stop";

  output Modelica.Units.NonSI.Temperature_degC TOutdoor = Building.outdoorTemperature;

  Room room;
  AirHandlingUnit unit;
  Modelica.Blocks.Sources.Step shutOff(height = -1, offset = 1, startTime = heatingShut);
  Modelica.Blocks.Sources.Ramp fan(
    height = -1, offset = 1, startTime = unitStopped, duration = stopDuration);
  Modelica.Blocks.Sources.Ramp wheel(
    height = -1, offset = 1, startTime = min(wheelStopped, unitStopped), duration = stopDuration);

equation
  connect(shutOff.y, unit.shutOff);
  connect(fan.y, unit.fan);
  connect(wheel.y, unit.wheelSpeed);
  connect(unit.supplyAir, room.ports[1]);
  connect(room.ports[2], unit.extractAir);
end UnitWithRoom;
