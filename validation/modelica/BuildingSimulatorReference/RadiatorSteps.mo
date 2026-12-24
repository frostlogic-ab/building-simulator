within BuildingSimulatorReference;
model RadiatorSteps "The radiator of the office alone, in a room that keeps its temperature, while its valve moves in steps"
  output Modelica.Units.NonSI.Temperature_degC TRoom = TwoRooms.roomSetpoint;
  output Modelica.Units.NonSI.Temperature_degC TSupply = TwoRooms.radiatorWaterIn;
  output Real valvePosition = valve.y_actual;

  Radiator radiator(number = 1);
  RadiatorValve valve(number = 1, y_start = 0);

protected
  constant Modelica.Units.SI.Time HOUR = 3600;
  Modelica.Blocks.Sources.TimeTable opening(
    table = [0, 0; 600, 0; 600, 1; 2*HOUR, 1; 2*HOUR, 0.5; 4*HOUR, 0.5; 4*HOUR, 0; 8*HOUR, 0]);
  // What the pump of the building has left for the radiators at the flow that it is built for.
  Buildings.Fluid.Sources.Boundary_pT supply(
    redeclare package Medium = Water,
    p = 300000 + 1000*(TwoRooms.pumpPressure - TwoRooms.secondaryPressureDrop),
    T = TwoRooms.radiatorWaterIn + 273.15,
    nPorts = 1);
  Buildings.Fluid.Sources.Boundary_pT back(redeclare package Medium = Water, p = 300000, nPorts = 1);
  Modelica.Thermal.HeatTransfer.Sources.FixedTemperature room[2](each T = TwoRooms.roomSetpoint + 273.15);

equation
  connect(opening.y, valve.y);
  connect(supply.ports[1], valve.port_a);
  connect(valve.port_b, radiator.port_a);
  connect(radiator.port_b, back.ports[1]);
  connect(room[1].port, radiator.heatPortCon);
  connect(room[2].port, radiator.heatPortRad);
end RadiatorSteps;
