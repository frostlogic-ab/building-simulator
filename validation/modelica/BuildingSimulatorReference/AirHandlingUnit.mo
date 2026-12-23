within BuildingSimulatorReference;
model AirHandlingUnit "Wheel, heating coil and supply air temperature control, with an ideal air flow"
  Modelica.Fluid.Interfaces.FluidPort_b supplyAir(redeclare package Medium = Air);
  Modelica.Fluid.Interfaces.FluidPort_a extractAir(redeclare package Medium = Air);
  Modelica.Blocks.Interfaces.RealInput fan "Share of the air flow";
  Modelica.Blocks.Interfaces.RealInput wheelSpeed "Share of full speed";
  Modelica.Blocks.Interfaces.RealInput shutOff "Commanded opening of the shut-off valve";

  output Real airFlow(unit = "l/s") = fan*Building.airFlow;
  output Modelica.Units.NonSI.Temperature_degC TAfterWheel = afterWheel.T - 273.15;
  output Modelica.Units.NonSI.Temperature_degC TSupply = supply.T - 273.15;

  HeatingCoil coil(yValve_start = 0.5);

protected
  Buildings.Fluid.Sources.MassFlowSource_T outdoorAir(
    redeclare package Medium = Air,
    use_m_flow_in = true,
    T = Building.outdoorTemperature + 273.15,
    X = dryAir,
    nPorts = 1);
  Buildings.Fluid.Sources.Boundary_pT exhaustAir(
    redeclare package Medium = Air,
    T = Building.outdoorTemperature + 273.15,
    X = dryAir,
    nPorts = 1);
  Wheel wheel;
  Buildings.Fluid.Sensors.TemperatureTwoPort afterWheel(
    redeclare package Medium = Air,
    m_flow_nominal = airMassFlow,
    allowFlowReversal = false,
    tau = 0);
  Buildings.Fluid.Sensors.TemperatureTwoPort supply(
    redeclare package Medium = Air,
    m_flow_nominal = airMassFlow,
    allowFlowReversal = false,
    tau = 0);
  Buildings.Controls.Continuous.LimPID controller(
    controllerType = Modelica.Blocks.Types.SimpleController.PI,
    k = 0.02,
    Ti = 120,
    yMax = 1,
    yMin = 0);

equation
  outdoorAir.m_flow_in = fan*airMassFlow;
  controller.u_s = Building.supplyAirSetpoint;
  controller.u_m = supply.T - 273.15;
  coil.yValve = if fan < 0.99 then 0 else controller.y;
  connect(shutOff, coil.yShutOff);
  connect(wheelSpeed, wheel.uSpe);
  connect(outdoorAir.ports[1], wheel.port_a1);
  connect(wheel.port_b1, afterWheel.port_a);
  connect(afterWheel.port_b, coil.air_a);
  connect(coil.air_b, supply.port_a);
  connect(supply.port_b, supplyAir);
  connect(extractAir, wheel.port_a2);
  connect(wheel.port_b2, exhaustAir.ports[1]);
end AirHandlingUnit;
