within BuildingSimulatorReference;
model HeatingCoil "Heating coil with its valves and the heating water: Buildings.Fluid.HeatExchangers.DryCoilCounterFlow"
  Modelica.Fluid.Interfaces.FluidPort_a air_a(redeclare package Medium = Air);
  Modelica.Fluid.Interfaces.FluidPort_b air_b(redeclare package Medium = Air);
  Modelica.Blocks.Interfaces.RealInput yValve "Commanded opening of the control valve";
  Modelica.Blocks.Interfaces.RealInput yShutOff "Commanded opening of the shut-off valve";
  parameter Real yValve_start = 0;

  output Real valvePosition = controlValve.y_actual;
  output Real shutOffValvePosition = shutOffValve.y_actual;
  output Modelica.Units.SI.MassFlowRate waterFlow = coil.port_a1.m_flow;
  output Modelica.Units.NonSI.Temperature_degC TReturn = coil.T1[elements] - 273.15
    "Water where it leaves the coil";
  output Modelica.Units.SI.HeatFlowRate Q_flow = coil.Q2_flow "Heat to the air";

protected
  constant Modelica.Units.SI.SpecificHeatCapacity cpWater = 4184;
  constant Modelica.Units.SI.SpecificHeatCapacity cpAir = 1006;
  constant Modelica.Units.SI.SpecificHeatCapacity cpCopper = 385
    "Assumption, the building file gives only the mass of the metal";
  constant Modelica.Units.SI.PressureDifference dpValve = 5000 "Assumption";
  constant Modelica.Units.SI.PressureDifference dpCoilAndPipes = 5000
    "Assumption, gives the control valve an authority of about 0.5";
  constant Modelica.Units.SI.PressureDifference dpShutOff = 500 "Assumption";
  constant Modelica.Units.SI.PressureDifference dpAvailable = dpValve + dpCoilAndPipes + dpShutOff;
  constant Integer elements = 40
    "Gives 99% of the coil power at the design point, where an ideal counterflow coil gives all of it";

  parameter Modelica.Units.SI.HeatFlowRate Q_nominal = 1000*Building.coilPower;
  parameter Modelica.Units.SI.MassFlowRate mWater_nominal = Q_nominal/cpWater/(Building.coilWaterIn - Building.coilWaterOut);
  parameter Real airOut(unit = "degC") = Building.coilAirIn + Q_nominal/cpAir/airMassFlow;
  parameter Modelica.Units.SI.TemperatureDifference dTHot = Building.coilWaterIn - airOut;
  parameter Modelica.Units.SI.TemperatureDifference dTCold = Building.coilWaterOut - Building.coilAirIn;
  parameter Modelica.Units.SI.ThermalConductance UA_nominal = Q_nominal*log(dTHot/dTCold)/(dTHot - dTCold);

  Buildings.Fluid.Sources.Boundary_pT supplyWater(
    redeclare package Medium = Water,
    p = 300000 + dpAvailable,
    T = Building.heatingSupplyTemperature + 273.15,
    nPorts = 1);
  Buildings.Fluid.Sources.Boundary_pT returnWater(
    redeclare package Medium = Water,
    p = 300000,
    T = Building.coilWaterOut + 273.15,
    nPorts = 1);
  Buildings.Fluid.Actuators.Valves.TwoWayLinear shutOffValve(
    redeclare package Medium = Water,
    m_flow_nominal = mWater_nominal,
    dpValve_nominal = dpShutOff,
    l = 1e-6,
    strokeTime = 30,
    y_start = 1);
  Buildings.Fluid.Actuators.Valves.TwoWayEqualPercentage controlValve(
    redeclare package Medium = Water,
    m_flow_nominal = mWater_nominal,
    dpValve_nominal = dpValve,
    dpFixed_nominal = dpCoilAndPipes,
    y_start = yValve_start);
  // The library defines the time constants of the metal and the water as
  // C = 2 UA tau_m and V = m_flow tau1 / rho. It has the first in each element, and divides
  // both UA and tau_m by their number.
  Buildings.Fluid.HeatExchangers.DryCoilCounterFlow coil(
    redeclare package Medium1 = Water,
    redeclare package Medium2 = Air,
    m1_flow_nominal = mWater_nominal,
    m2_flow_nominal = airMassFlow,
    dp1_nominal = 0,
    dp2_nominal = 0,
    nEle = elements,
    UA_nominal = UA_nominal,
    tau1 = Building.coilWaterVolume/1000*Water.d_const/mWater_nominal,
    tau2 = 0.5/elements,
    tau_m = elements*Building.coilMetalMass*cpCopper/(2*UA_nominal),
    allowFlowReversal1 = false,
    allowFlowReversal2 = false,
    energyDynamics = Modelica.Fluid.Types.Dynamics.FixedInitial);

equation
  connect(supplyWater.ports[1], shutOffValve.port_a);
  connect(shutOffValve.port_b, controlValve.port_a);
  connect(controlValve.port_b, coil.port_a1);
  connect(coil.port_b1, returnWater.ports[1]);
  connect(air_a, coil.port_a2);
  connect(coil.port_b2, air_b);
  connect(yShutOff, shutOffValve.y);
  connect(yValve, controlValve.y);
end HeatingCoil;
