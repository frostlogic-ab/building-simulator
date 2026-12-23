within BuildingSimulatorReference;
model ValveStep "The coil alone at its design air temperature, while the control valve opens and closes in steps"
  output Real airFlow(unit = "l/s") = Building.airFlow;
  output Modelica.Units.NonSI.Temperature_degC TAirIn = Building.coilAirIn;
  output Modelica.Units.NonSI.Temperature_degC TSupply = supply.T - 273.15;

  HeatingCoil coil(yValve_start = 0);
  Modelica.Blocks.Sources.TimeTable valve(
    table = [0, 0; 600, 0; 600, 1; 3000, 1; 3000, 0.5; 5400, 0.5; 5400, 0; 7800, 0]);
  Buildings.Fluid.Sources.MassFlowSource_T air(
    redeclare package Medium = Air,
    m_flow = airMassFlow,
    T = Building.coilAirIn + 273.15,
    X = dryAir,
    nPorts = 1);
  Buildings.Fluid.Sources.Boundary_pT out(redeclare package Medium = Air, nPorts = 1);
  Buildings.Fluid.Sensors.TemperatureTwoPort supply(
    redeclare package Medium = Air, m_flow_nominal = airMassFlow, allowFlowReversal = false, tau = 0);

equation
  coil.yShutOff = 1;
  connect(valve.y, coil.yValve);
  connect(air.ports[1], coil.air_a);
  connect(coil.air_b, supply.port_a);
  connect(supply.port_b, out.ports[1]);
end ValveStep;
