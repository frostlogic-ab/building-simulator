within BuildingSimulatorReference;
model WheelStop "The wheel alone, between outdoor air and extract air at the room setpoint"
  parameter Modelica.Units.SI.Time stopTime = 600 "The wheel starts to stop";
  parameter Modelica.Units.SI.Time stopDuration = 60;

  output Real wheelSpeed = speed.y;
  output Real airFlow(unit = "l/s") = Building.airFlow;
  output Modelica.Units.NonSI.Temperature_degC TOutdoor = Building.outdoorTemperature;
  output Modelica.Units.NonSI.Temperature_degC TExtract = Building.roomSetpoint;
  output Modelica.Units.NonSI.Temperature_degC TAfterWheel = afterWheel.T - 273.15;
  output Modelica.Units.NonSI.Temperature_degC TExhaust = afterWheelExhaust.T - 273.15;

  Wheel wheel;
  Modelica.Blocks.Sources.Ramp speed(
    height = -1, offset = 1, startTime = stopTime, duration = stopDuration);
  Buildings.Fluid.Sources.MassFlowSource_T air[2](
    redeclare each package Medium = Air,
    each m_flow = airMassFlow,
    T = {Building.outdoorTemperature + 273.15, Building.roomSetpoint + 273.15},
    each X = dryAir,
    each nPorts = 1) "Outdoor air and extract air";
  Buildings.Fluid.Sources.Boundary_pT out[2](
    redeclare each package Medium = Air,
    each nPorts = 1);
  Buildings.Fluid.Sensors.TemperatureTwoPort afterWheel(
    redeclare package Medium = Air, m_flow_nominal = airMassFlow, allowFlowReversal = false, tau = 0);
  Buildings.Fluid.Sensors.TemperatureTwoPort afterWheelExhaust(
    redeclare package Medium = Air, m_flow_nominal = airMassFlow, allowFlowReversal = false, tau = 0);

equation
  connect(speed.y, wheel.uSpe);
  connect(air[1].ports[1], wheel.port_a1);
  connect(air[2].ports[1], wheel.port_a2);
  connect(wheel.port_b1, afterWheel.port_a);
  connect(afterWheel.port_b, out[1].ports[1]);
  connect(wheel.port_b2, afterWheelExhaust.port_a);
  connect(afterWheelExhaust.port_b, out[2].ports[1]);
end WheelStop;
