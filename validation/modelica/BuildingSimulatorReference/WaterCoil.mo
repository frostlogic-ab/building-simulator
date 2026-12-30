within BuildingSimulatorReference;
model WaterCoil "A coil between water and air whose flows and temperatures are given: Buildings.Fluid.HeatExchangers.DryCoilCounterFlow, or WetCoilCounterFlow where water may settle"
  replaceable model Coil = Buildings.Fluid.HeatExchangers.DryCoilCounterFlow;

  // What it is built for. It cools the air when its water enters colder.
  parameter Real power(unit = "kW") "Between water and air, in either direction";
  parameter Real nominalAirFlow(unit = "l/s");
  parameter Real nominalAirIn(unit = "degC");
  parameter Real nominalWaterIn(unit = "degC");
  parameter Real nominalWaterOut(unit = "degC");
  parameter Real waterVolume(unit = "l");
  parameter Modelica.Units.SI.Mass metalMass;

  Modelica.Blocks.Interfaces.RealInput airShare "Of the air flow that it is built for";
  Modelica.Blocks.Interfaces.RealInput waterShare "Of the water flow that it is built for";
  Modelica.Blocks.Interfaces.RealInput TAirIn(unit = "degC");
  Modelica.Blocks.Interfaces.RealInput TWaterIn(unit = "degC");
  parameter Modelica.Units.SI.MassFraction moisture = 0 "In each kg of the air that enters";

  output Real airFlow(unit = "l/s") = airShare*nominalAirFlow;
  output Modelica.Units.SI.MassFlowRate waterFlow = waterShare*mWater_nominal;
  output Modelica.Units.NonSI.Temperature_degC TAirOut = leaving.T - 273.15;
  output Modelica.Units.NonSI.Temperature_degC TWaterOut = coil.T1[elements] - 273.15;
  output Modelica.Units.SI.HeatFlowRate Q_flow = coil.Q2_flow "Heat to the air, with that of its moisture";

protected
  constant Modelica.Units.SI.SpecificHeatCapacity cpWater = 4184;
  constant Modelica.Units.SI.SpecificHeatCapacity cpAir = 1006;
  constant Modelica.Units.SI.SpecificHeatCapacity cpCopper = 385 "Assumption, as in HeatingCoil";
  constant Integer elements = 40 "As in HeatingCoil";

  parameter Real direction = if nominalWaterIn > nominalAirIn then 1 else -1;
  parameter Modelica.Units.SI.HeatFlowRate Q_nominal = 1000*power;
  parameter Modelica.Units.SI.MassFlowRate mAir_nominal = nominalAirFlow/1000*1.2;
  parameter Modelica.Units.SI.MassFlowRate mWater_nominal = Q_nominal/cpWater/abs(nominalWaterIn - nominalWaterOut);
  parameter Real airOut(unit = "degC") = nominalAirIn + direction*Q_nominal/cpAir/mAir_nominal;
  parameter Modelica.Units.SI.TemperatureDifference dTHot = abs(nominalWaterIn - airOut);
  parameter Modelica.Units.SI.TemperatureDifference dTCold = abs(nominalWaterOut - nominalAirIn);
  parameter Modelica.Units.SI.ThermalConductance UA_nominal = Q_nominal*log(dTHot/dTCold)/(dTHot - dTCold);

  Buildings.Fluid.Sources.MassFlowSource_T water(
    redeclare package Medium = Water,
    use_m_flow_in = true,
    use_T_in = true,
    nPorts = 1);
  Buildings.Fluid.Sources.Boundary_pT waterOut(redeclare package Medium = Water, nPorts = 1);
  Buildings.Fluid.Sources.MassFlowSource_T air(
    redeclare package Medium = Air,
    use_m_flow_in = true,
    use_T_in = true,
    X = {moisture, 1 - moisture},
    nPorts = 1);
  Buildings.Fluid.Sources.Boundary_pT airOutlet(redeclare package Medium = Air, nPorts = 1);
  Buildings.Fluid.Sensors.TemperatureTwoPort leaving(
    redeclare package Medium = Air, m_flow_nominal = mAir_nominal, allowFlowReversal = false, tau = 0);
  // See HeatingCoil for the time constants.
  Coil coil(
    redeclare package Medium1 = Water,
    redeclare package Medium2 = Air,
    m1_flow_nominal = mWater_nominal,
    m2_flow_nominal = mAir_nominal,
    dp1_nominal = 0,
    dp2_nominal = 0,
    nEle = elements,
    UA_nominal = UA_nominal,
    tau1 = waterVolume/1000*Water.d_const/mWater_nominal,
    tau2 = 0.5/elements,
    tau_m = elements*metalMass*cpCopper/(2*UA_nominal),
    allowFlowReversal1 = false,
    allowFlowReversal2 = false,
    energyDynamics = Modelica.Fluid.Types.Dynamics.FixedInitial);

equation
  water.m_flow_in = waterFlow;
  water.T_in = TWaterIn + 273.15;
  air.m_flow_in = airShare*mAir_nominal;
  air.T_in = TAirIn + 273.15;
  connect(water.ports[1], coil.port_a1);
  connect(coil.port_b1, waterOut.ports[1]);
  connect(air.ports[1], coil.port_a2);
  connect(coil.port_b2, leaving.port_a);
  connect(leaving.port_b, airOutlet.ports[1]);
end WaterCoil;
