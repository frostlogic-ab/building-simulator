within BuildingSimulatorReference;
model Substation "Heat exchanger between district heating and the building, with its control valve: Buildings.Fluid.HeatExchangers.DryCoilCounterFlow"
  Modelica.Fluid.Interfaces.FluidPort_a back(redeclare package Medium = Water) "Water from the building";
  Modelica.Fluid.Interfaces.FluidPort_b supply(redeclare package Medium = Water) "Water to the building";
  Modelica.Blocks.Interfaces.RealInput TDistrict(unit = "K") "Water from the network";
  Modelica.Blocks.Interfaces.BooleanInput isPumpOn "The valve shuts when the pump stops";

  output Real valvePosition = valve.y_actual;
  output Modelica.Units.SI.MassFlowRate districtFlow = exchanger.port_a1.m_flow;
  output Modelica.Units.NonSI.Temperature_degC TSupply = exchanger.T2[1] - 273.15
    "Water where it leaves for the building";
  output Modelica.Units.NonSI.Temperature_degC TDistrictReturn = exchanger.T1[elements] - 273.15
    "Water where it goes back to the network";
  output Modelica.Units.SI.HeatFlowRate Q_flow = exchanger.Q2_flow "Heat to the building";
  output Modelica.Units.NonSI.Temperature_degC TMean =
    (water*HeatingWater.cp*(sum(exchanger.T1) + sum(exchanger.T2)) + metal*sum(exchanger.T_m))
    /(2*water*HeatingWater.cp + metal)/elements - 273.15 "All that holds heat in the exchanger, on average";

protected
  constant Integer elements = 40;
  constant Modelica.Units.SI.SpecificHeatCapacity cpSteel = 500;
  constant Real exponent = 0.8
    "Turbulent flow, and the default of the plate heat exchanger in the library";

  parameter Modelica.Units.SI.HeatFlowRate Q_nominal = 1000*TwoRooms.heatingPower;
  parameter Modelica.Units.SI.TemperatureDifference dTHot = TwoRooms.districtWaterIn - TwoRooms.buildingWaterOut;
  parameter Modelica.Units.SI.TemperatureDifference dTCold = TwoRooms.districtWaterOut - TwoRooms.buildingWaterIn;
  parameter Modelica.Units.SI.ThermalConductance UA_nominal = Q_nominal*log(dTHot/dTCold)/(dTHot - dTCold);
  parameter Modelica.Units.SI.Mass water = TwoRooms.exchangerWaterVolume/1000*Water.d_const "On each side";
  parameter Modelica.Units.SI.HeatCapacity metal = TwoRooms.exchangerMetalMass*cpSteel;

  Buildings.Fluid.Sources.Boundary_pT network(
    redeclare package Medium = Water,
    p = 300000 + 1000*TwoRooms.districtPressure,
    use_T_in = true,
    nPorts = 1);
  Buildings.Fluid.Sources.Boundary_pT networkReturn(redeclare package Medium = Water, p = 300000, nPorts = 1);
  Buildings.Fluid.Actuators.Valves.TwoWayEqualPercentage valve(
    redeclare package Medium = Water,
    CvData = Buildings.Fluid.Types.CvTypes.Kv,
    Kv = TwoRooms.controlValveKvs,
    m_flow_nominal = HeatingWater.districtFlow,
    dpFixed_nominal = 1000*TwoRooms.primaryPressureDrop
      + HeatingWater.pressureAt(TwoRooms.districtValveKvs, HeatingWater.districtFlow)
      + HeatingWater.pressureAt(TwoRooms.heatMeterKvs, HeatingWater.districtFlow),
    allowFlowReversal = false,
    strokeTime = 60,
    y_start = 0.3);
  // Medium 1 is the district heating water, medium 2 that of the building. For the metal, the
  // library has C = 2 UA tau_m in each element, and divides both UA and tau_m by their number.
  Buildings.Fluid.HeatExchangers.DryCoilCounterFlow exchanger(
    redeclare package Medium1 = Water,
    redeclare package Medium2 = Water,
    m1_flow_nominal = HeatingWater.districtFlow,
    m2_flow_nominal = HeatingWater.substationFlow,
    dp1_nominal = 0,
    dp2_nominal = 0,
    nEle = elements,
    UA_nominal = UA_nominal,
    r_nominal = (HeatingWater.substationFlow/HeatingWater.districtFlow)^exponent,
    n_w = exponent,
    n_a = exponent,
    tau1 = water/HeatingWater.districtFlow,
    tau2 = water/HeatingWater.substationFlow/elements,
    tau_m = elements*metal/(2*UA_nominal),
    allowFlowReversal1 = false,
    allowFlowReversal2 = false,
    energyDynamics = Modelica.Fluid.Types.Dynamics.FixedInitial);
  Buildings.Controls.Continuous.LimPID controller(
    controllerType = Modelica.Blocks.Types.SimpleController.PI,
    k = 0.01,
    Ti = 60,
    yMax = 1,
    yMin = 0,
    xi_start = 0.3);

equation
  connect(TDistrict, network.T_in);
  controller.u_s = TwoRooms.supplySetpoint;
  controller.u_m = TSupply;
  valve.y = if isPumpOn then controller.y else 0;
  connect(network.ports[1], valve.port_a);
  connect(valve.port_b, exchanger.port_a1);
  connect(exchanger.port_b1, networkReturn.ports[1]);
  connect(back, exchanger.port_a2);
  connect(exchanger.port_b2, supply);
end Substation;
